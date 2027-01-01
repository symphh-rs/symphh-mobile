package io.github.symphhrs.symphh;

import android.Manifest;
import android.content.ActivityNotFoundException;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.media.AudioAttributes;
import android.media.AudioDeviceCallback;
import android.media.AudioDeviceInfo;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Objects;

/**
 * Between the app, which is Rust, and what Android keeps for Java.
 *
 * <p>The public methods are called by {@code src/phone/android.rs}, by name and from any thread.
 * The other way there is {@link #tell}, which that file answers.
 */
public final class Phone {
    static final String TAG = "sympHH";

    // What the app is told. The same numbers stand in src/phone/android.rs.
    static final int PLAY = 0;
    static final int PAUSE = 1;
    static final int TOGGLE = 2;
    static final int NEXT = 3;
    static final int PREVIOUS = 4;
    /** With the seconds into the song. */
    static final int SEEK = 5;
    /** Another app or a call has the sound now. */
    static final int SOUND_TAKEN = 6;
    /** And has given it back. */
    static final int SOUND_BACK = 7;
    /** The headphones were pulled out, or went out of reach. */
    static final int UNPLUGGED = 8;
    /** Whether the app may read the music on the phone: 1 or 0. */
    static final int MAY_READ_MUSIC = 9;
    static final int LIKE = 10;
    static final int SHUFFLE = 11;
    /** What the sound goes to now: 0 the phone's speaker, 1 by cable, 2 by Bluetooth. */
    static final int HEADPHONES = 12;
    /** Whether the network is one that is paid by the megabyte: 1 or 0. */
    static final int METERED = 13;
    /** The file asked for was written, or has been read: 1. Or it was not: 0. */
    static final int FILE_DONE = 14;
    /** Whether the phone's volume was put at nothing: 1, or 0 when it goes up from there. */
    static final int SILENT = 15;

    /** What {@link Song#buttons} is made of. */
    static final int CAN_LIKE = 1;
    static final int LIKED = 2;
    static final int CAN_SHUFFLE = 4;
    static final int SHUFFLED = 8;
    /** Somebody else chooses the songs, so there is no skipping and no seeking. */
    static final int LED = 16;

    static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static volatile Context app;
    /** The screen, while there is one. Main thread. */
    private static SymphhActivity screen;

    private Phone() {}

    private static native void event(int what, float value);

    static void tell(int what, float value) {
        try {
            event(what, value);
        } catch (UnsatisfiedLinkError early) {
            // Rust puts its half in place as the app starts.
            Log.w(TAG, "nobody listens yet to " + what);
        }
    }

    // ---- The screen ------------------------------------------------------

    static void arrive(SymphhActivity activity) {
        app = activity.getApplicationContext();
        screen = activity;
    }

    static void leave(SymphhActivity activity) {
        if (screen == activity) screen = null;
        PlaybackService.end(activity);
        release();
    }

    public static void keepAwake(boolean on) {
        MAIN.post(() -> {
            if (screen == null) return;
            if (on) screen.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else screen.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    /**
     * Whether the clock, the battery and the bar at the bottom are light, for a dark screen under
     * them. Before Android 11 the app does not reach under them, and they are as the theme says.
     */
    public static void lightClock(boolean light) {
        if (Build.VERSION.SDK_INT < 30) return;
        MAIN.post(() -> {
            if (screen == null) return;
            WindowInsetsController bars = screen.getWindow().getInsetsController();
            int dark = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            if (bars != null) bars.setSystemBarsAppearance(light ? 0 : dark, dark);
        });
    }

    // ---- The music on the phone ------------------------------------------

    private static String musicPermission() {
        return Build.VERSION.SDK_INT >= 33
                ? Manifest.permission.READ_MEDIA_AUDIO
                : Manifest.permission.READ_EXTERNAL_STORAGE;
    }

    public static boolean mayReadMusic() {
        return app.checkSelfPermission(musicPermission()) == PackageManager.PERMISSION_GRANTED;
    }

    public static void askForMusic() {
        MAIN.post(() -> {
            if (screen == null) answered();
            else screen.requestPermissions(new String[] {musicPermission()}, SymphhActivity.MUSIC);
        });
    }

    static void answered() {
        tell(MAY_READ_MUSIC, mayReadMusic() ? 1 : 0);
    }

    // ---- The sound -------------------------------------------------------

    /** What the music does under a short sound, such as a message arriving. */
    private static final int QUIETER = 0;
    private static final int PAUSES = 1;

    private static int notices = QUIETER;
    /** Play along with other apps, and let none but a call stop the music. */
    private static boolean mixes;
    /** Whose turn it is to be heard, as asked for the last time. Null: it is not asked. */
    private static AudioFocusRequest focus;
    /** One listener for all requests: by it Android knows that they are of one player. */
    private static final AudioManager.OnAudioFocusChangeListener HEARD = Phone::heard;

    /**
     * After a loss for good nothing comes back. Under a short sound Android turns the music down
     * by itself, and tells of it only where it is asked to leave that be.
     */
    private static void heard(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_GAIN:
                tell(SOUND_BACK, 0);
                break;
            case AudioManager.AUDIOFOCUS_LOSS:
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                tell(SOUND_TAKEN, 0);
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK:
                if (notices == PAUSES) tell(SOUND_TAKEN, 0);
                break;
            default:
                break;
        }
    }

    /** Take the sound, which stops the music of other apps. False during a call. */
    public static synchronized boolean takeSound() {
        AudioManager audio = app.getSystemService(AudioManager.class);
        if (mixes) return !inCall(audio.getMode());
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build())
                .setWillPauseWhenDucked(notices != QUIETER)
                .setOnAudioFocusChangeListener(HEARD, MAIN)
                .build();
        return audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
    }

    private static synchronized void release() {
        if (focus != null) app.getSystemService(AudioManager.class).abandonAudioFocusRequest(focus);
        focus = null;
    }

    /** How to get on with other apps from here on, also with the music that plays now. */
    public static void manners(int notices, boolean mixes, boolean silence) {
        MAIN.post(() -> {
            // Before Android 12 nothing tells of a call but the sound being taken.
            boolean along = mixes && Build.VERSION.SDK_INT >= 31;
            boolean other = Phone.notices != notices || Phone.mixes != along;
            boolean had;
            synchronized (Phone.class) {
                had = focus != null;
                Phone.notices = notices;
                Phone.mixes = along;
            }
            if (other && had) {
                if (along) release();
                else takeSound();
            }
            watchVolume(silence);
        });
    }

    // ---- Calls, for music that plays along with other apps ----------------

    private static boolean called;

    private static boolean inCall(int mode) {
        return mode == AudioManager.MODE_RINGTONE
                || mode == AudioManager.MODE_IN_CALL
                || mode == AudioManager.MODE_IN_COMMUNICATION;
    }

    private static void lookAtMode(int mode) {
        boolean now = inCall(mode);
        if (now == called) return;
        called = now;
        // Whoever has asked for the sound is told by its being taken.
        if (mixes) tell(now ? SOUND_TAKEN : SOUND_BACK, 0);
    }

    // ---- The volume ------------------------------------------------------

    /** Sent by the system at each change, though it is not among the documented ones. */
    private static final String VOLUME_CHANGED = "android.media.VOLUME_CHANGED_ACTION";

    private static boolean silent;
    private static BroadcastReceiver volumeWatch;

    private static void watchVolume(boolean on) {
        if (on == (volumeWatch != null)) return;
        if (!on) {
            app.unregisterReceiver(volumeWatch);
            volumeWatch = null;
            return;
        }
        silent = level() == 0;
        volumeWatch = new BroadcastReceiver() {
            @Override public void onReceive(Context context, Intent intent) {
                boolean now = level() == 0;
                if (now == silent) return;
                silent = now;
                tell(SILENT, now ? 1 : 0);
            }
        };
        IntentFilter filter = new IntentFilter(VOLUME_CHANGED);
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(volumeWatch, filter, Context.RECEIVER_NOT_EXPORTED);
        else app.registerReceiver(volumeWatch, filter);
    }

    private static int level() {
        return app.getSystemService(AudioManager.class).getStreamVolume(AudioManager.STREAM_MUSIC);
    }

    /** Where the phone's own volume stands, in words. */
    public static String volume() {
        return level() + " of "
                + app.getSystemService(AudioManager.class).getStreamMaxVolume(AudioManager.STREAM_MUSIC);
    }

    // ---- Headphones and the network --------------------------------------

    private static boolean listening;
    /** As last told. Main thread, but for the name. */
    private static int ears = -1;
    private static volatile String earsName;
    private static int metered = -1;

    /** Tell of headphones and of the network from here on, and how things stand now. */
    public static void listen() {
        MAIN.post(() -> {
            if (listening) return;
            listening = true;
            // Called at once with those that are there already.
            app.getSystemService(AudioManager.class).registerAudioDeviceCallback(new AudioDeviceCallback() {
                @Override public void onAudioDevicesAdded(AudioDeviceInfo[] added) {
                    lookAtEars();
                }

                @Override public void onAudioDevicesRemoved(AudioDeviceInfo[] removed) {
                    lookAtEars();
                }
            }, MAIN);
            if (Build.VERSION.SDK_INT >= 31) {
                AudioManager audio = app.getSystemService(AudioManager.class);
                audio.addOnModeChangedListener(MAIN::post, Phone::lookAtMode);
            }
            app.getSystemService(ConnectivityManager.class).registerDefaultNetworkCallback(
                    new ConnectivityManager.NetworkCallback() {
                        @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities can) {
                            int now = can.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) ? 0 : 1;
                            if (now == metered) return;
                            metered = now;
                            tell(METERED, now);
                        }
                    }, MAIN);
        });
    }

    private static void lookAtEars() {
        int found = 0;
        String name = null;
        AudioManager audio = app.getSystemService(AudioManager.class);
        for (AudioDeviceInfo device : audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            int kind = earsOf(device.getType());
            if (kind <= found) continue;
            found = kind;
            CharSequence called = device.getProductName();
            // What has no name of its own is given the phone's.
            boolean own = called != null && called.length() > 0 && !Build.MODEL.contentEquals(called);
            name = own ? called.toString() : null;
        }
        if (found == ears && Objects.equals(name, earsName)) return;
        ears = found;
        earsName = name;
        tell(HEADPHONES, found);
    }

    private static int earsOf(int type) {
        switch (type) {
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES:
            case AudioDeviceInfo.TYPE_WIRED_HEADSET:
            case AudioDeviceInfo.TYPE_USB_HEADSET:
            case AudioDeviceInfo.TYPE_USB_DEVICE:
                return 1;
            case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP:
            case AudioDeviceInfo.TYPE_BLE_HEADSET:
            case AudioDeviceInfo.TYPE_HEARING_AID:
                return 2;
            default:
                return 0;
        }
    }

    /** The name of the headphones, or null where they have none. */
    public static String headphones() {
        return earsName;
    }

    // ---- A file the person picks -----------------------------------------

    /** More than settings ever are. */
    private static final int LARGEST = 1 << 20;

    /** On its way out to a file, or come in from one. */
    private static volatile String text;

    /** Ask where to, and write these words there. */
    public static void saveText(String name, String words) {
        text = words;
        pick(SymphhActivity.SAVE, new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .setType("application/json").putExtra(Intent.EXTRA_TITLE, name));
    }

    /** Ask for a file and read it. {@link #takeText} has it once {@link #FILE_DONE} says so. */
    public static void openText() {
        text = null;
        // Any kind: not every phone knows one like this for what it is.
        pick(SymphhActivity.OPEN, new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*"));
    }

    public static String takeText() {
        String taken = text;
        text = null;
        return taken;
    }

    private static void pick(int code, Intent ask) {
        MAIN.post(() -> {
            try {
                if (screen != null) {
                    screen.startActivityForResult(ask.addCategory(Intent.CATEGORY_OPENABLE), code);
                    return;
                }
            } catch (ActivityNotFoundException none) {
                Log.w(TAG, "this phone has nothing to pick a file with", none);
            }
            tell(FILE_DONE, 0);
        });
    }

    /** {@code file} is null when the person went back without one. */
    static void picked(int code, Uri file) {
        if (file == null) {
            tell(FILE_DONE, 0);
            return;
        }
        // The file may be on a server of somebody's.
        new Thread(() -> {
            boolean done = false;
            try {
                if (code == SymphhActivity.SAVE) write(file, takeText());
                else text = read(file);
                done = true;
            } catch (IOException | RuntimeException error) {
                Log.w(TAG, "the file picked is no use", error);
            }
            tell(FILE_DONE, done ? 1 : 0);
        }, "file").start();
    }

    private static void write(Uri file, String words) throws IOException {
        // All of what was there goes.
        try (OutputStream out = app.getContentResolver().openOutputStream(file, "wt")) {
            if (out == null || words == null) throw new IOException("nowhere to write");
            out.write(words.getBytes(StandardCharsets.UTF_8));
        }
    }

    private static String read(Uri file) throws IOException {
        try (InputStream in = app.getContentResolver().openInputStream(file)) {
            if (in == null) throw new IOException("nothing to read");
            ByteArrayOutputStream all = new ByteArrayOutputStream();
            byte[] some = new byte[8192];
            for (int count = in.read(some); count >= 0; count = in.read(some)) {
                all.write(some, 0, count);
                if (all.size() > LARGEST) throw new IOException("too large for settings");
            }
            return new String(all.toByteArray(), StandardCharsets.UTF_8);
        }
    }

    // ---- What plays ------------------------------------------------------

    /**
     * The song, for the notification and the lock screen. {@code cover} is a file, or null, and
     * {@code buttons} says which there are besides the usual ones.
     */
    public static void show(String title, String artist, String album, long lengthMs,
            long positionMs, boolean going, boolean playing, float speed, String cover, int buttons) {
        Song song = new Song(title, artist, album, lengthMs, positionMs,
                SystemClock.elapsedRealtime(), going, playing, speed, cover, buttons);
        MAIN.post(() -> PlaybackService.show(app, song));
    }

    public static void clear() {
        MAIN.post(() -> PlaybackService.show(app, null));
    }

    /** What plays, and where in it, at the moment {@code at} on the clock since the phone started. */
    static final class Song {
        final String title;
        final String artist;
        final String album;
        final long lengthMs;
        final long positionMs;
        final long at;
        /** It plays, or will as soon as it has been fetched. */
        final boolean going;
        final boolean playing;
        final float speed;
        final String cover;
        final int buttons;

        Song(String title, String artist, String album, long lengthMs, long positionMs, long at,
                boolean going, boolean playing, float speed, String cover, int buttons) {
            this.title = title;
            this.artist = artist;
            this.album = album;
            this.lengthMs = lengthMs;
            this.positionMs = positionMs;
            this.at = at;
            this.going = going;
            this.playing = playing;
            this.speed = speed;
            this.cover = cover;
            this.buttons = buttons;
        }

        boolean has(int button) {
            return (buttons & button) != 0;
        }
    }
}

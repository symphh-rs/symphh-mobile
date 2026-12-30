package io.github.symphhrs.symphh;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.WindowInsetsController;
import android.view.WindowManager;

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
        AudioManager audio = app.getSystemService(AudioManager.class);
        audio.abandonAudioFocusRequest(FOCUS);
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

    /**
     * Whose turn it is to be heard. Android turns music down by itself under a short sound, such
     * as a message arriving, so that is not told. After a loss for good nothing comes back.
     */
    private static final AudioFocusRequest FOCUS =
            new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                    .setAudioAttributes(new AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_MEDIA)
                            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                            .build())
                    .setOnAudioFocusChangeListener(Phone::heard, MAIN)
                    .build();

    private static void heard(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_GAIN:
                tell(SOUND_BACK, 0);
                break;
            case AudioManager.AUDIOFOCUS_LOSS:
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                tell(SOUND_TAKEN, 0);
                break;
            default:
                break;
        }
    }

    /** Take the sound, which stops the music of other apps. False during a call. */
    public static boolean takeSound() {
        AudioManager audio = app.getSystemService(AudioManager.class);
        return audio.requestAudioFocus(FOCUS) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
    }

    // ---- What plays ------------------------------------------------------

    /** The song, for the notification and the lock screen. {@code cover} is a file, or null. */
    public static void show(String title, String artist, String album, long lengthMs,
            long positionMs, boolean going, boolean playing, float speed, String cover) {
        Song song = new Song(title, artist, album, lengthMs, positionMs,
                SystemClock.elapsedRealtime(), going, playing, speed, cover);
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

        Song(String title, String artist, String album, long lengthMs, long positionMs, long at,
                boolean going, boolean playing, float speed, String cover) {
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
        }
    }
}

package io.github.symphhrs.symphh;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Bundle;
import android.os.IBinder;
import android.os.PowerManager;
import android.util.Log;

import java.util.Objects;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Keeps the app running while music plays and its screen is away, and shows the song with its
 * buttons in the notifications and on the lock screen. It plays nothing itself: the app does, and
 * hears from here what was pressed. All of it runs on the main thread but the reading of covers.
 */
public final class PlaybackService extends Service {
    private static final String CHANNEL = "playing";
    private static final int NOTIFICATION = 1;
    /** How long the phone is kept awake after a pause, for the app to write down where it was. */
    private static final long AWAKE_MS = 10 * 1000;
    /** The longest side of a cover on the lock screen. */
    private static final int COVER = 512;

    /** The service, while there is one, and what it is to show. */
    private static PlaybackService running;
    private static Phone.Song song;

    private MediaSession session;
    private NotificationManager notifications;
    private PowerManager.WakeLock awake;
    private final ExecutorService reader = Executors.newSingleThreadExecutor();
    private boolean inFront;
    /** The song the session's words and picture are of. */
    private Phone.Song told;
    /** The last cover asked for, and its picture once it has been read. */
    private String coverFile;
    private Bitmap cover;
    private boolean coverIsNew;

    private final Runnable sleep = () -> awake.release();

    /** The headphones are about to be gone. Android says so before the sound moves elsewhere. */
    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            Phone.tell(Phone.UNPLUGGED, 0);
        }
    };

    /**
     * Show this song, or nothing. The service starts with the first that is to play, also while it
     * is still being fetched: by the time it is there the phone may be locked, and Android lets no
     * service start from behind a locked screen.
     */
    static void show(Context context, Phone.Song next) {
        song = next;
        if (running != null) {
            if (next == null) running.stopSelf();
            else running.update();
        } else if (next != null && next.going) {
            try {
                context.startForegroundService(new Intent(context, PlaybackService.class));
            } catch (IllegalStateException refused) {
                // Android 12 and later: not from behind another app.
                Log.w(Phone.TAG, "the playback service may not start now", refused);
            }
        }
    }

    /** The app is on the screen: what Android refused before is allowed now. */
    static void showAgain(Context context) {
        if (running == null) show(context, song);
    }

    static void end(Context context) {
        song = null;
        context.stopService(new Intent(context, PlaybackService.class));
    }

    @Override public void onCreate() {
        super.onCreate();
        running = this;
        notifications = getSystemService(NotificationManager.class);
        NotificationChannel channel =
                new NotificationChannel(CHANNEL, "Playing", NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        notifications.createNotificationChannel(channel);

        session = new MediaSession(this, Phone.TAG);
        session.setCallback(new Buttons(), Phone.MAIN);
        session.setSessionActivity(openApp());

        awake = getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "symphh:playing");
        awake.setReferenceCounted(false);
        registerReceiver(unplugged, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        String pressed = intent == null ? null : intent.getAction();
        if (pressed != null) {
            press(pressed);
            if (song == null || pressed.equals("close")) {
                // Wiped away, or left over from an app that is gone, with nobody to play.
                notifications.cancel(NOTIFICATION);
                stopSelf();
            }
            return START_NOT_STICKY;
        }
        // Android wants the notification of a service started for the front within seconds, also
        // when the song has gone again by now.
        if (song == null) {
            goToFront(new Notification.Builder(this, CHANNEL)
                    .setSmallIcon(R.drawable.playing).setContentTitle(Phone.TAG).build());
            stopSelf();
        } else {
            update();
            if (!inFront) goToFront(notification(song));
        }
        return START_NOT_STICKY;
    }

    @Override public void onDestroy() {
        running = null;
        Phone.MAIN.removeCallbacks(sleep);
        unregisterReceiver(unplugged);
        reader.shutdown();
        awake.release();
        session.release();
        notifications.cancel(NOTIFICATION);
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) {
        return null;
    }

    // ---- Showing ---------------------------------------------------------

    private void update() {
        Phone.Song now = song;
        readCover(now.cover);
        if (told == null || coverIsNew || !sameWords(told, now)) {
            MediaMetadata.Builder words = new MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, now.title)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, now.artist)
                    .putString(MediaMetadata.METADATA_KEY_ALBUM, now.album);
            // Left out where it is not known: 0 would be a song that is over.
            if (now.lengthMs > 0) words.putLong(MediaMetadata.METADATA_KEY_DURATION, now.lengthMs);
            if (cover != null) words.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover);
            session.setMetadata(words.build());
            coverIsNew = false;
        }
        told = now;
        long actions = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_STOP;
        if (!now.has(Phone.LED)) {
            actions |= PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                    | PlaybackState.ACTION_SEEK_TO;
        }
        PlaybackState.Builder state = new PlaybackState.Builder()
                .setActions(actions)
                .setState(now.playing ? PlaybackState.STATE_PLAYING
                                : now.going ? PlaybackState.STATE_BUFFERING : PlaybackState.STATE_PAUSED,
                        now.positionMs, now.playing ? now.speed : 0, now.at);
        // From Android 13 on the notification has its buttons from here too.
        if (now.has(Phone.CAN_LIKE)) state.addCustomAction("like", likes(now), heart(now));
        if (now.has(Phone.CAN_SHUFFLE)) state.addCustomAction("shuffle", shuffles(now), arrows(now));
        session.setPlaybackState(state.build());
        session.setActive(true);

        Phone.MAIN.removeCallbacks(sleep);
        Notification notification = notification(now);
        if (now.going) {
            awake.acquire();
            goToFront(notification);
        } else {
            // It stays in the front while paused, or Android would end it within minutes, and the
            // song could be taken up again from the lock screen no more. It costs nothing there,
            // and goes when its notification is wiped away.
            notifications.notify(NOTIFICATION, notification);
            Phone.MAIN.postDelayed(sleep, AWAKE_MS);
        }
    }

    private static boolean sameWords(Phone.Song a, Phone.Song b) {
        return a.title.equals(b.title) && a.artist.equals(b.artist) && a.album.equals(b.album)
                && a.lengthMs == b.lengthMs && Objects.equals(a.cover, b.cover);
    }

    private void goToFront(Notification notification) {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTIFICATION, notification,
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(NOTIFICATION, notification);
            }
            inFront = true;
        } catch (IllegalStateException refused) {
            // Android 12 and later, from behind another app. The music plays all the same,
            // for as long as Android leaves the app alone.
            Log.w(Phone.TAG, "the playback service may not come back to the front", refused);
            notifications.notify(NOTIFICATION, notification);
        }
    }

    private Notification notification(Phone.Song now) {
        boolean led = now.has(Phone.LED);
        Notification.Builder builder = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.playing)
                .setContentTitle(now.title)
                .setContentText(now.artist)
                .setSubText(now.album)
                .setContentIntent(openApp())
                .setCategory(Notification.CATEGORY_TRANSPORT)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setShowWhen(false)
                .setOngoing(now.going)
                .setDeleteIntent(presses("close"));
        // Up to Android 12 these are the buttons. Later ones go by the session.
        if (!led) builder.addAction(button(R.drawable.previous, "Previous", "previous"));
        builder.addAction(now.going
                ? button(R.drawable.pause, "Pause", "pause")
                : button(R.drawable.play, "Play", "play"));
        if (!led) builder.addAction(button(R.drawable.next, "Next", "next"));
        builder.setStyle(new Notification.MediaStyle()
                .setMediaSession(session.getSessionToken())
                .setShowActionsInCompactView(led ? new int[] {0} : new int[] {0, 1, 2}));
        if (now.has(Phone.CAN_LIKE)) builder.addAction(button(heart(now), likes(now), "like"));
        if (now.has(Phone.CAN_SHUFFLE)) builder.addAction(button(arrows(now), shuffles(now), "shuffle"));
        if (cover != null) builder.setLargeIcon(cover);
        return builder.build();
    }

    private static String likes(Phone.Song now) {
        return now.has(Phone.LIKED) ? "Unlike" : "Like";
    }

    private static int heart(Phone.Song now) {
        return now.has(Phone.LIKED) ? R.drawable.liked : R.drawable.like;
    }

    private static String shuffles(Phone.Song now) {
        return now.has(Phone.SHUFFLED) ? "Play in order" : "Shuffle";
    }

    private static int arrows(Phone.Song now) {
        return now.has(Phone.SHUFFLED) ? R.drawable.shuffled : R.drawable.shuffle;
    }

    private Notification.Action button(int icon, String name, String action) {
        return new Notification.Action.Builder(Icon.createWithResource(this, icon), name, presses(action))
                .build();
    }

    private PendingIntent presses(String action) {
        return PendingIntent.getService(this, 0,
                new Intent(this, PlaybackService.class).setAction(action),
                PendingIntent.FLAG_IMMUTABLE);
    }

    private PendingIntent openApp() {
        return PendingIntent.getActivity(this, 0,
                new Intent(this, SymphhActivity.class)
                        .setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER),
                PendingIntent.FLAG_IMMUTABLE);
    }

    /** Read the picture in this file, away from the main thread, and show it when it is there. */
    private void readCover(String file) {
        if (Objects.equals(file, coverFile)) return;
        coverFile = file;
        cover = null;
        coverIsNew = true;
        if (file == null) return;
        reader.execute(() -> {
            Bitmap picture = decode(file);
            Phone.MAIN.post(() -> {
                if (running != this || song == null || !file.equals(coverFile)) return;
                cover = picture;
                coverIsNew = true;
                update();
            });
        });
    }

    /** A picture no larger than it has to be: covers of 3000 pixels are common. */
    private static Bitmap decode(String file) {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(file, options);
        int side = Math.max(options.outWidth, options.outHeight);
        options.inSampleSize = 1;
        while (side / (options.inSampleSize * 2) >= COVER) options.inSampleSize *= 2;
        options.inJustDecodeBounds = false;
        Bitmap picture = BitmapFactory.decodeFile(file, options);
        if (picture == null) return null;
        float scale = (float) COVER / Math.max(picture.getWidth(), picture.getHeight());
        if (scale >= 1) return picture;
        return Bitmap.createScaledBitmap(picture, Math.max(1, Math.round(picture.getWidth() * scale)),
                Math.max(1, Math.round(picture.getHeight() * scale)), true);
    }

    // ---- What is pressed --------------------------------------------------

    private static void press(String action) {
        switch (action) {
            case "play":
                Phone.tell(Phone.PLAY, 0);
                break;
            case "pause":
            case "close":
                Phone.tell(Phone.PAUSE, 0);
                break;
            case "next":
                Phone.tell(Phone.NEXT, 0);
                break;
            case "previous":
                Phone.tell(Phone.PREVIOUS, 0);
                break;
            case "like":
                Phone.tell(Phone.LIKE, 0);
                break;
            case "shuffle":
                Phone.tell(Phone.SHUFFLE, 0);
                break;
            default:
                break;
        }
    }

    /** The lock screen, headphones, a car, a watch. Play/pause on one button is sorted out by Android. */
    private static final class Buttons extends MediaSession.Callback {
        @Override public void onPlay() {
            Phone.tell(Phone.PLAY, 0);
        }

        @Override public void onPause() {
            Phone.tell(Phone.PAUSE, 0);
        }

        @Override public void onStop() {
            Phone.tell(Phone.PAUSE, 0);
        }

        @Override public void onSkipToNext() {
            Phone.tell(Phone.NEXT, 0);
        }

        @Override public void onSkipToPrevious() {
            Phone.tell(Phone.PREVIOUS, 0);
        }

        @Override public void onCustomAction(String action, Bundle extras) {
            press(action);
        }

        @Override public void onSeekTo(long positionMs) {
            Phone.tell(Phone.SEEK, positionMs / 1000f);
        }
    }
}

package io.github.symphhrs.symphh;

import android.media.AudioManager;
import android.os.Bundle;

import dev.zed.gpui.GpuiActivity;

/** The app's one screen. GPUI draws all of it; here is only what Android asks an activity for. */
public final class SymphhActivity extends GpuiActivity {
    static final int MUSIC = 1;

    @Override protected void onCreate(Bundle state) {
        // Before the app itself starts, which this does.
        Phone.arrive(this);
        super.onCreate(state);
        // The volume keys are for the music, also while nothing plays.
        setVolumeControlStream(AudioManager.STREAM_MUSIC);
    }

    @Override protected void onResume() {
        super.onResume();
        PlaybackService.showAgain(this);
    }

    @Override protected void onDestroy() {
        Phone.leave(this);
        // The app ends in here, and takes the process with it (see src/lib.rs).
        super.onDestroy();
    }

    @Override public void onRequestPermissionsResult(int code, String[] names, int[] answers) {
        super.onRequestPermissionsResult(code, names, answers);
        if (code == MUSIC) Phone.answered();
    }
}

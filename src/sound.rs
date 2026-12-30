//! What a phone has to be told before the app may make a sound.

/// Tell the iPhone that this app plays music: its sound then ignores the
/// silent switch and goes on with the screen locked (with `audio` among the
/// background modes in `Info.plist`). Left unsaid, an app's sound is an
/// accompaniment that the switch silences and locking stops.
///
/// To be called before the engine opens its output. cpal watches the same
/// session for calls and pulled headphones but leaves its category alone.
#[cfg(target_os = "ios")]
pub fn prepare() -> Result<(), String> {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};

    // SAFETY: the shared session is the process's one audio session, made by
    // the system; the category is a constant of the system's. Both calls are
    // plain messages to it, made from the main thread.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let playback = AVAudioSessionCategoryPlayback.ok_or("the system has no playback category")?;
        session.setCategory_error(playback).map_err(|error| format!("setting the category: {error:?}"))?;
        session.setActive_error(true).map_err(|error| format!("making the session active: {error:?}"))?;
    }
    Ok(())
}

/// Nothing to say elsewhere.
#[cfg(not(target_os = "ios"))]
pub fn prepare() -> Result<(), String> {
    Ok(())
}

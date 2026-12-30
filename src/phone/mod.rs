//! What only a phone has: the lock screen, calls, headphones, the sleeping
//! screen, the clock above the app, the way back.
//!
//! On a computer nothing here does anything, so that the rest of the app need
//! not ask where it runs.

use std::path::Path;

use futures::channel::{mpsc::UnboundedSender, oneshot};

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod system;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[path = "elsewhere.rs"]
mod system;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod system;

/// What the phone asks of the app or tells it.
///
/// The system stops the output at an interruption, and may when what it went
/// to is gone. On a stopped output nothing is heard, and the engine's `play`
/// and `seek` wait for ever. So after any of the last four, call
/// `prepare_sound` and open the output again before playing or seeking.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code, reason = "only a phone sends them"))]
pub enum Event {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    /// Seconds into the song.
    SeekTo(f32),
    /// Another app or a call took the sound away. An end need not follow: the
    /// music app that took it may just go on.
    InterruptionBegan,
    /// It is over. `resume`: the system says the music may go on by itself.
    InterruptionEnded { resume: bool },
    /// What the sound went to is gone (headphones pulled out): pause. It may
    /// be said twice for one pull.
    OutputGone,
    /// The system restarted its audio, and nothing opened before then sounds
    /// any more: open the output again. Not sent when the sound merely goes
    /// somewhere else, which the output follows by itself.
    OutputChanged,
}

/// The song, for the lock screen.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code, reason = "only a phone has a lock screen"))]
pub struct NowPlaying<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    /// How long the song is. 0 where that is not known.
    pub secs: u32,
    /// Seconds into the song. The lock screen counts on from here by itself.
    pub position: f32,
    /// It plays, or will as soon as it has been fetched.
    pub going: bool,
    pub playing: bool,
    pub speed: f32,
    /// The picture's file, which need not be there yet.
    pub cover: Option<&'a Path>,
}

/// Register with the system. Call once, on the main thread, after the app has
/// started. Events may be sent from any thread.
pub fn start(events: UnboundedSender<Event>) {
    system::start(events);
}

/// What the lock screen and Control Centre, or Android's notifications, show. `None` clears them. Main
/// thread. Cheap when called often: a cover already shown is not read again,
/// and the system is told only when something is new.
pub fn show(now: Option<NowPlaying>) {
    system::show(now);
}

/// Say that this app plays music, which stops the music of other apps: on an
/// iPhone by its audio session, on Android by taking the audio focus. To be
/// called before the output is opened, each time. May be called from any
/// thread; blocks briefly.
pub fn prepare_sound() -> Result<(), String> {
    system::prepare_sound()
}

/// Keep the screen from going dark while the visualiser or lyrics show. Main thread.
pub fn keep_awake(on: bool) {
    system::keep_awake(on);
}

/// Whether the clock and battery over the app are drawn light. Main thread.
pub fn light_clock(light: bool) {
    system::light_clock(light);
}

/// Whether the app can be drawn larger or smaller than the phone's own scale.
pub const CAN_SCALE: bool = cfg!(target_os = "android");

/// Draw everything this much larger or smaller. `None`: at the phone's own
/// scale.
pub fn set_scale(scale: Option<f32>) {
    system::set_scale(scale.unwrap_or(1.));
}

/// What Android's Back does. `handler` says whether there was anything to go
/// back from; when there was not, the app leaves the screen and plays on. An
/// iPhone has no such button, only the swipe from the edge, which GPUI tells
/// of by itself. Main thread, both this and the handler.
pub fn on_back(handler: impl FnMut() -> bool + 'static) {
    system::on_back(handler);
}

/// Ask the person to let the app read the music on the phone, which Android
/// wants. `None` where there is nothing to ask, or they have said yes before.
/// Otherwise their answer, which is no if it never comes.
pub fn ask_for_music() -> Option<oneshot::Receiver<bool>> {
    system::ask_for_music()
}

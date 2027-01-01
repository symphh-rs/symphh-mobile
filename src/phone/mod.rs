//! What only a phone has: the lock screen, calls, headphones, the sleeping
//! screen, the clock above the app, the way back.
//!
//! On a computer nothing here does anything, so that the rest of the app need
//! not ask where it runs.

use std::path::Path;

use futures::channel::{mpsc::UnboundedSender, oneshot};

use crate::session::Notices;

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod system;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[path = "elsewhere.rs"]
mod system;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod system;

/// What the sound goes to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android tells of them"))]
pub enum Ears {
    /// The phone's own speaker, or a loudspeaker.
    #[default]
    None,
    Cable,
    Bluetooth,
}

/// What the phone asks of the app or tells it.
///
/// The system stops the output at an interruption, and may when what it went
/// to is gone. On a stopped output nothing is heard, and the engine's `play`
/// and `seek` wait for ever. So after `InterruptionBegan`,
/// `InterruptionEnded`, `OutputGone` and `OutputChanged`, call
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
    /// Headphones came or went. Told once at the start too.
    Headphones(Ears),
    /// Whether the network is mobile data, or another that is paid for by the
    /// megabyte. Told once at the start too.
    Metered(bool),
    /// The buttons of the notification.
    Like,
    Shuffle,
    /// The phone's volume was put at nothing, or up from there. Only told
    /// where `Manners` asks for it.
    Silent(bool),
}

/// How the app gets on with others that make a sound. On an iPhone the system
/// settles it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android asks"))]
pub struct Manners {
    /// What a short sound of another app does to the music.
    pub notices: Notices,
    /// Play along with other apps: none is stopped, and none stops the music
    /// but a call. From Android 12 on, where calls are told of by themselves.
    pub mixes: bool,
    /// Tell when the volume is put at nothing.
    pub tells_silence: bool,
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
    /// Whether it is liked. `None`: there is to be no button for it.
    pub liked: Option<bool>,
    /// The same for the queue being shuffled.
    pub shuffled: Option<bool>,
    /// Somebody else chooses the songs: there is no skipping here, and no
    /// going to another place in the song.
    pub led: bool,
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

/// How to get on with other apps from here on.
pub fn set_manners(manners: Manners) {
    system::set_manners(manners);
}

/// Where the phone's own volume stands: "9 of 17". `None` where that is not
/// known.
pub fn volume() -> Option<String> {
    system::volume()
}

/// Keep the screen from going dark while the visualiser or lyrics show. Main thread.
pub fn keep_awake(on: bool) {
    system::keep_awake(on);
}

/// Whether the clock and battery over the app are drawn light. Main thread.
pub fn light_clock(light: bool) {
    system::light_clock(light);
}

/// Whether there is what only Android has so far: word of headphones and of
/// mobile data, files to pick, buttons of our own on the lock screen. Settings
/// about them are left out elsewhere, but not on a computer, where the app is
/// tried out.
pub const HAS_MORE: bool = cfg!(not(target_os = "ios"));

/// The name of the headphones that are in or connected, where they have one.
pub fn headphones() -> Option<String> {
    system::headphones()
}

/// Ask where to and write a file there. The answer is whether it was written.
pub fn save_text(name: &str, text: String) -> oneshot::Receiver<bool> {
    system::save_text(name, text)
}

/// Ask for a file and read it. The answer is empty if none was picked, or it
/// could not be read.
pub fn open_text() -> oneshot::Receiver<Option<String>> {
    system::open_text()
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

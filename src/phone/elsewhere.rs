//! Not a phone: nothing to register with, and nothing to say.

use futures::channel::{mpsc::UnboundedSender, oneshot};

use super::{Event, Manners, NowPlaying};

/// No events come, and the receiver finds its channel closed.
pub fn start(_: UnboundedSender<Event>) {}

pub fn show(_: Option<NowPlaying>) {}

pub fn prepare_sound() -> Result<(), String> {
    Ok(())
}

pub fn set_manners(_: Manners) {}

pub fn volume() -> Option<String> {
    None
}

pub fn keep_awake(_: bool) {}

pub fn light_clock(_: bool) {}

pub fn set_scale(_: f32) {}

pub fn on_back(_: impl FnMut() -> bool + 'static) {}

pub fn headphones() -> Option<String> {
    None
}

/// On a computer, where this is only tried out, nobody is asked: it goes to
/// the folder the app was started in.
const FILE: &str = "sympHH-settings.json";

pub fn save_text(_: &str, text: String) -> oneshot::Receiver<bool> {
    let (answer, answered) = oneshot::channel();
    let _ = answer.send(std::fs::write(FILE, text).is_ok());
    answered
}

pub fn open_text() -> oneshot::Receiver<Option<String>> {
    let (answer, answered) = oneshot::channel();
    let _ = answer.send(std::fs::read_to_string(FILE).ok());
    answered
}

pub fn ask_for_music() -> Option<oneshot::Receiver<bool>> {
    None
}

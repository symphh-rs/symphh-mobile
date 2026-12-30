//! Not a phone: nothing to register with, and nothing to say.

use futures::channel::{mpsc::UnboundedSender, oneshot};

use super::{Event, NowPlaying};

/// No events come, and the receiver finds its channel closed.
pub fn start(_: UnboundedSender<Event>) {}

pub fn show(_: Option<NowPlaying>) {}

pub fn prepare_sound() -> Result<(), String> {
    Ok(())
}

pub fn keep_awake(_: bool) {}

pub fn light_clock(_: bool) {}

pub fn set_scale(_: f32) {}

pub fn on_back(_: impl FnMut() -> bool + 'static) {}

pub fn ask_for_music() -> Option<oneshot::Receiver<bool>> {
    None
}

//! Not a phone: nothing to register with, and nothing to say.

use futures::channel::mpsc::UnboundedSender;

use super::{Event, NowPlaying};

/// No events come, and the receiver finds its channel closed.
pub fn start(_: UnboundedSender<Event>) {}

pub fn show(_: Option<NowPlaying>) {}

pub fn prepare_sound() -> Result<(), String> {
    Ok(())
}

pub fn keep_awake(_: bool) {}

//! A thing that a finger pushes sideways to go to the song before or after:
//! the small player, and the cover on the big one.

use std::time::Instant;

use super::seek::settled;
use super::touch::{Aside, Pull};

/// How far it has to be pushed, as a part of its width.
const ENOUGH: f32 = 0.22;

/// Where a finger wants to go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    Next,
    Previous,
}

pub struct Skip {
    pub aside: Aside,
    /// How far to the right of its place it is, in pixels.
    at: f32,
    held: bool,
    seen: Instant,
}

impl Skip {
    pub fn new() -> Self {
        Self { aside: Aside::default(), at: 0., held: false, seen: Instant::now() }
    }

    /// The finger went on, or is gone. `wide` is how wide the thing is. Let go
    /// where it was pushed far enough, the song to go to: that one then comes
    /// in from the other side.
    pub fn moved(&mut self, pull: Pull, wide: f32) -> Option<To> {
        self.seen = Instant::now();
        if let Pull::By(by) = pull {
            self.held = true;
            self.at += by;
            return None;
        }
        self.held = false;
        if pull == Pull::Broken || self.at.abs() < wide * ENOUGH {
            return None;
        }
        let to = if self.at < 0. { To::Next } else { To::Previous };
        self.at = -self.at.signum() * wide * 0.5;
        Some(to)
    }

    /// Glide back to its place. True while it is on the way.
    pub fn step(&mut self) -> bool {
        let seconds = self.seen.elapsed().as_secs_f32().min(0.1);
        self.seen = Instant::now();
        if !self.held {
            self.at = settled(self.at / 100., 0., seconds, 14.) * 100.;
        }
        self.at != 0. && !self.held
    }

    /// How far it is from its place, and how much of it still shows.
    pub fn place(&self, wide: f32) -> (f32, f32) {
        (self.at, (1. - self.at.abs() / wide.max(1.) * 1.4).clamp(0., 1.))
    }
}

#[cfg(test)]
mod tests {
    use super::{Pull, Skip, To};

    #[test]
    fn a_push_to_the_left_brings_the_next_song_from_the_right() {
        let mut skip = Skip::new();
        assert_eq!(skip.moved(Pull::By(-60.), 300.), None);
        assert_eq!(skip.moved(Pull::By(-20.), 300.), None);
        assert_eq!(skip.moved(Pull::LetGo, 300.), Some(To::Next));
        assert_eq!(skip.place(300.).0, 150.);
        skip.moved(Pull::By(100.), 300.);
        assert_eq!(skip.moved(Pull::LetGo, 300.), Some(To::Previous));
    }

    #[test]
    fn a_push_the_phone_breaks_off_goes_to_no_other_song() {
        let mut skip = Skip::new();
        skip.moved(Pull::By(-200.), 300.);
        assert_eq!(skip.moved(Pull::Broken, 300.), None);
        assert_eq!(skip.place(300.).0, -200., "it glides back from there");
        assert!(!skip.held);
    }

    #[test]
    fn a_small_push_only_comes_back() {
        let mut skip = Skip::new();
        skip.moved(Pull::By(40.), 300.);
        assert_eq!(skip.moved(Pull::LetGo, 300.), None);
        assert_eq!(skip.place(300.).0, 40.);
        for _ in 0..200 {
            skip.seen -= std::time::Duration::from_millis(16);
            skip.step();
        }
        assert_eq!(skip.place(300.), (0., 1.));
    }
}

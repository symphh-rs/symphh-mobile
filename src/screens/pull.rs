//! Pulling a thing that lies over the page down with a finger: a sheet, or
//! the player.

use std::time::{Duration, Instant};

use gpui_kit::*;

use super::{Shell, Slide};

/// Let go this far down, in pixels, it closes.
const FAR: f32 = 120.;
/// Let go at this speed, in pixels a second, it closes sooner.
const QUICK: f32 = 500.;
/// A finger that rested this long before it left was not on its way anywhere.
const RESTED: Duration = Duration::from_millis(80);

/// What came of it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pulled {
    Nothing,
    Moved,
    /// Let go so that it is to close.
    Closes,
}

pub(super) struct Pull {
    /// How far down it is, in pixels.
    pub down: Slide,
    held: bool,
    /// A finger came down in the right place and has yet to move. GPUI tells
    /// of that one only where it stopped a glide.
    waits: bool,
    speed: f32,
    moved: Instant,
}

impl Pull {
    pub fn none() -> Self {
        Self { down: Slide::resting(0.), held: false, waits: false, speed: 0., moved: Instant::now() }
    }

    /// A finger moves on the screen. It takes hold where it sets off
    /// downwards and `may` says so, and then has it until it is gone.
    pub fn follow(&mut self, event: &ScrollEvent, may: bool) -> Pulled {
        let (by, now) = (f32::from(event.delta.pixel_delta(px(20.)).y), Instant::now());
        let started = event.touch_phase == TouchPhase::Started;
        if started && by == 0. {
            self.waits = may;
            return Pulled::Nothing;
        }
        let waited = by != 0. && std::mem::take(&mut self.waits);
        match event.touch_phase {
            TouchPhase::Started | TouchPhase::Moved if by > 0. && (waited || started && may) => {
                self.hold(now);
                self.by(by, now);
            }
            _ if !self.held => return Pulled::Nothing,
            TouchPhase::Started => _ = self.let_go(now),
            TouchPhase::Moved => self.by(by, now),
            TouchPhase::Ended if self.let_go(now) => return Pulled::Closes,
            TouchPhase::Ended => {}
            TouchPhase::Cancelled => {
                self.held = false;
                self.down.go(0.);
            }
        }
        Pulled::Moved
    }

    fn hold(&mut self, now: Instant) {
        (self.held, self.speed, self.moved) = (true, 0., now);
    }

    /// The finger went this much further down.
    fn by(&mut self, pixels: f32, now: Instant) {
        let passed = now.duration_since(self.moved).as_secs_f32().max(0.004);
        self.speed = self.speed * 0.4 + pixels / passed * 0.6;
        self.moved = now;
        self.down = Slide::resting((self.down.at + pixels).max(0.));
    }

    /// The finger is gone. True when it is to close, or it goes back up.
    fn let_go(&mut self, now: Instant) -> bool {
        self.held = false;
        let on_its_way = self.speed > QUICK && self.down.at > 16. && now.duration_since(self.moved) < RESTED;
        let closes = self.down.at > FAR || on_its_way;
        if !closes {
            self.down.go(0.);
        }
        closes
    }
}

/// A layer that tells the shell of every finger that moves on the screen, and
/// whether it came down on this layer. It hears of them after all that is
/// drawn before it, and goes on hearing of a finger that has left it: GPUI
/// tells of one where it came down, and what is pulled moves away from there.
pub(super) fn listen(
    shell: WeakEntity<Shell>,
    tell: impl Fn(&mut Shell, &ScrollEvent, bool, &mut Window, &mut Context<Shell>) + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase.bubble() && event.source == ScrollSource::Touch {
                    let on_it = bounds.contains(&event.position);
                    shell.update(cx, |shell, cx| tell(shell, event, on_it, window, cx)).ok();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Pull};

    /// Pull by `step` pixels every 16 ms, `times` times, and rest before
    /// letting go.
    fn pulled(step: f32, times: u32, rest: u64) -> (f32, bool) {
        let start = Instant::now();
        let mut pull = Pull::none();
        pull.hold(start);
        for n in 1..=times {
            pull.by(step, start + Duration::from_millis(16) * n);
        }
        let at = pull.down.at;
        (at, pull.let_go(start + Duration::from_millis(16) * times + Duration::from_millis(rest)))
    }

    #[test]
    fn a_long_or_a_quick_pull_closes() {
        assert_eq!(pulled(2., 70, 300), (140., true), "far");
        assert_eq!(pulled(12., 5, 0), (60., true), "quick");
        assert_eq!(pulled(12., 5, 300), (60., false), "quick, and then at rest");
        assert_eq!(pulled(2., 30, 0), (60., false), "slow and short");
        assert_eq!(pulled(-5., 10, 0), (0., false), "up");
    }
}

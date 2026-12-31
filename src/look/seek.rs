//! The seek bar: the part that was played as a wave in the cover's colours,
//! a thumb, and a straight line for the rest, fainter where the song has yet to
//! arrive. The desktop app's, for a finger.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use gpui_kit::*;

use super::drawing::Ink;
use super::material::{Flow, Rgb, flow_through};

/// How high the bar is drawn. What a finger can take hold of is higher.
pub const BAR: Pixels = px(20.);

/// Room at both ends for the round ends of the line.
const END: f32 = 2.;

/// How much of its colour the line keeps where the song is not here yet.
const YET_TO_COME: f32 = 0.4;

/// What moves in the bar from one frame to the next.
pub struct Tide {
    flow: Flow,
    /// What the flow was last made of: the cover's colours, and whether they
    /// are to show on a dark theme.
    made_of: Option<(Vec<Rgb>, bool)>,
    drift: f32,
    /// How far the wave has travelled, in radians.
    travel: f32,
    /// How high it stands: 1 while music plays, 0 when it lies flat.
    swell: f32,
    seen: Instant,
}

impl Tide {
    pub fn new() -> Self {
        Self { flow: Flow::default(), made_of: None, drift: 0., travel: 0., swell: 0., seen: Instant::now() }
    }

    /// Bring it up to now, and give back the seconds since the last time.
    /// `energy` is how lively the music is, 0..=1. `colours` are the cover's.
    /// `waves` and `flows`: the played part is a wave, and its colours move.
    pub fn step(&mut self, moving: bool, energy: f32, waves: bool, flows: bool, colours: Vec<Rgb>, dark: bool) -> f32 {
        let now = Instant::now();
        // After a pause without frames it goes on from where it was.
        let seconds = now.duration_since(self.seen).as_secs_f32().min(0.1);
        self.seen = now;
        if moving && flows {
            self.drift = drifted(self.drift, seconds, energy);
        }
        // One wavelength about every 1.4 seconds.
        self.travel = (self.travel + seconds / 1.4 * TAU) % TAU;
        self.swell = settled(self.swell, if moving && waves { 1. } else { 0. }, seconds, 9.);
        if self.made_of.as_ref().is_none_or(|(made_of, was_dark)| *made_of != colours || *was_dark != dark) {
            self.flow.aim(flow_through(&colours, dark));
            self.made_of = Some((colours, dark));
        }
        self.flow.step(Duration::from_secs_f32(seconds));
        seconds
    }

    /// Whether the next frame will look different though no music plays.
    pub fn restless(&self) -> bool {
        self.swell > 0. || self.flow.fading()
    }

    pub fn ink(&self) -> Ink {
        match self.flow.shown().is_empty() {
            true => Ink::Single(transparent_black()),
            false => Ink::Flow { colours: self.flow.shown().clone(), drift: self.drift },
        }
    }

    /// The bar with `part` (0..=1) of the song played, and `loaded` of it here.
    pub fn wave(&self, part: f32, loaded: f32, rest: Hsla) -> Wave {
        Wave { part, loaded, ink: self.ink(), travel: self.travel, swell: self.swell, rest }
    }
}

/// The bar as it is at one moment.
pub struct Wave {
    part: f32,
    loaded: f32,
    ink: Ink,
    travel: f32,
    swell: f32,
    rest: Hsla,
}

impl Wave {
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        const HALF: f32 = 2.;
        let mid = bounds.origin.y + bounds.size.height / 2.;
        let left = bounds.origin.x + px(END);
        let whole = f32::from(bounds.size.width - px(END * 2.)).max(1.);
        let split = whole * self.part;

        // A path blends between two colours at most, so the wave is drawn in
        // pieces whose round ends overlap in the same colour.
        let spot = |x: f32| {
            let phase = x / 28. * TAU - self.travel;
            point(left + px(x), mid + px(phase.sin() * 3.5 * self.swell))
        };
        for (from, to) in colour_pieces(split) {
            let options = StrokeOptions { line_width: 2. * HALF, line_cap: LineCap::Round, ..Default::default() };
            let mut piece = PathBuilder::default().with_style(PathStyle::Stroke(options));
            piece.move_to(spot(from));
            let mut x = from;
            while x < to {
                x = (x + 2.).min(to);
                piece.line_to(spot(x));
            }
            if let Ok(path) = piece.build() {
                let stop = |x: f32, end| linear_color_stop(self.ink.at(x / whole), end);
                window.paint_path(path, linear_gradient(90., stop(from - HALF, 0.), stop(to + HALF, 1.)));
            }
        }

        // Thumb, then the part still to play.
        let thumb = Bounds::new(point(left + px(split - 2.), mid - px(10.)), size(px(4.), px(20.)));
        window.paint_quad(fill(thumb, self.ink.at(self.part)).corner_radii(px(2.)));
        let begins = split + 8.;
        let mut line = |to: f32, colour: Hsla| {
            if begins < to {
                let line = Bounds::new(point(left + px(begins), mid - px(HALF)), size(px(to - begins), px(2. * HALF)));
                window.paint_quad(fill(line, colour).corner_radii(px(HALF)));
            }
        };
        if self.loaded < 1. {
            line(whole, self.rest.opacity(YET_TO_COME));
        }
        line(whole * self.loaded.min(1.), self.rest);
    }
}

/// Which part of the song (0..=1) is at `x` on a bar that begins at `left`
/// and is `width` wide. Past an end it is that end.
pub fn part_at(x: f32, left: f32, width: f32) -> f32 {
    ((x - left - END) / (width - END * 2.).max(1.)).clamp(0., 1.)
}

/// `at` moved towards `to` as far as `seconds` allow. The same whatever the
/// number of frames, and there once it is close.
pub fn settled(at: f32, to: f32, seconds: f32, speed: f32) -> f32 {
    let now = to + (at - to) * (-seconds * speed).exp();
    if (now - to).abs() < 0.004 { to } else { now }
}

/// How far the flowing colours have moved, in turns, `seconds` after `drift`.
fn drifted(drift: f32, seconds: f32, energy: f32) -> f32 {
    (drift + seconds.min(0.1) * (0.06 + 0.12 * energy)) % 1.
}

/// Where to divide `length` pixels of a line whose colour changes along it.
fn colour_pieces(length: f32) -> Vec<(f32, f32)> {
    const LONGEST: f32 = 24.;
    let pieces = (length.max(0.) / LONGEST).ceil();
    let at = |n: f32| if n == pieces { length } else { n * LONGEST };
    (0..pieces as usize).map(|n| (at(n as f32), at(n as f32 + 1.))).collect()
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings in GPUI's own `test` attribute.
    use super::{colour_pieces, drifted, part_at, settled};

    #[test]
    fn the_pieces_of_a_line_join_up() {
        assert!(colour_pieces(0.).is_empty());
        assert!(colour_pieces(-3.).is_empty());
        assert_eq!(colour_pieces(10.), [(0., 10.)]);
        let pieces = colour_pieces(60.);
        assert_eq!(pieces, [(0., 24.), (24., 48.), (48., 60.)]);
    }

    #[test]
    fn a_finger_past_the_end_means_the_end() {
        assert_eq!(part_at(-20., 10., 104.), 0.);
        assert_eq!(part_at(500., 10., 104.), 1.);
        assert!((part_at(62., 10., 104.) - 0.5).abs() < 1e-6);
        // No bar yet: nothing to divide by.
        assert_eq!(part_at(5., 0., 0.), 1.);
    }

    #[test]
    fn colours_flow_on_and_come_round() {
        assert!(drifted(0.2, 1. / 60., 0.5) > 0.2);
        assert!(drifted(0.9999, 0.1, 1.) < 0.1, "a turn is over at 1");
        // Frames that did not come do not count.
        assert_eq!(drifted(0., 30., 0.), drifted(0., 0.1, 0.));
    }

    #[test]
    fn settling_does_not_hang_on_the_number_of_frames() {
        let slow = settled(0., 100., 0.1, 9.);
        let quick = (0..10).fold(0., |at, _| settled(at, 100., 0.01, 9.));
        assert!((slow - quick).abs() < 0.01, "{slow} {quick}");
        assert_eq!(settled(99.999, 100., 0.01, 9.), 100.);
    }
}

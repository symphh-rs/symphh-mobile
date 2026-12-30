//! The visualiser's ring: the sound drawn round the cover, in the cover's
//! colours. The Ring of the desktop app.

use std::f32::consts::{FRAC_PI_2, TAU};

use gpui_kit::*;
use symphh_engine::visualizer::curve;

use super::seek::Ink;

/// The ring as it is at one moment.
pub struct Ring {
    /// How loud each pitch is, 0..=1, the lowest first.
    pub levels: Vec<f32>,
    /// How far it has turned, in radians.
    pub turn: f32,
    pub ink: Ink,
    /// What it is filled with, thinly.
    pub glow: Hsla,
    /// What it is drawn over, for the line that lets some of it through.
    pub behind: Hsla,
}

/// Half the width of the cover in the middle, as a share of the drawing's
/// side. It swells with the bass.
pub fn cover_radius(levels: &[f32]) -> f32 {
    let bass = levels.iter().take(8).sum::<f32>() / 8.;
    0.3 * (1. + 0.08 * bass)
}

impl Ring {
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let side = f32::from(bounds.size.width.min(bounds.size.height));
        let radius = side * cover_radius(&self.levels);
        let centre = bounds.center();
        // The loudest the ring may reach is the edge of the drawing.
        let reach = (side / 2. - radius - 10.).max(12.);
        // There and back again, so that it is the same on both sides, and
        // smoothed into many more points than there are pitches.
        let mirrored: Vec<f32> = self.levels.iter().chain(self.levels.iter().rev()).copied().collect();
        let around = curve(&mirrored, 3, true);
        let total = around.len();
        let outline = |extra: f32| -> Vec<Point<Pixels>> {
            let spot = |(i, level): (usize, &f32)| {
                // Quiet detail is lifted, or it would be a bare circle.
                let r = radius + 8. + level.powf(0.7) * reach * extra;
                let angle = TAU * i as f32 / total.max(1) as f32 - FRAC_PI_2 + self.turn;
                point(centre.x + px(r * angle.cos()), centre.y + px(r * angle.sin()))
            };
            around.iter().enumerate().map(spot).collect()
        };
        let whole = outline(1.);
        let mut halo = PathBuilder::fill();
        for (i, to) in whole.iter().enumerate() {
            if i == 0 { halo.move_to(*to) } else { halo.line_to(*to) }
        }
        halo.close();
        if let Ok(path) = halo.build() {
            window.paint_path(path, self.glow.opacity(0.16));
        }
        // An echo of the shape closer in gives it depth.
        let behind = self.behind.blend(self.glow.opacity(0.16));
        for (mut points, width, alpha) in [(outline(0.55), 2., 0.45), (whole, 3., 1.)] {
            points.extend(points.first().copied());
            self.line(&points, width, alpha, behind, window);
        }
    }

    /// A path has one colour, so a line that flows through several is drawn
    /// in short pieces. Their round ends overlap, which only a solid colour
    /// hides: a faint line is blended with what is behind it first.
    fn line(&self, points: &[Point<Pixels>], width: f32, alpha: f32, behind: Hsla, window: &mut Window) {
        const PIECE: usize = 3;
        let last = points.len().saturating_sub(1);
        for start in (0..last).step_by(PIECE) {
            let end = (start + PIECE).min(last);
            let options = StrokeOptions { line_width: width, line_cap: LineCap::Round, ..Default::default() };
            let mut line = PathBuilder::default().with_style(PathStyle::Stroke(options));
            line.move_to(points[start]);
            points[start + 1..=end].iter().for_each(|to| line.line_to(*to));
            let colour = self.ink.at((start + end) as f32 / 2. / last as f32).opacity(alpha);
            if let Ok(path) = line.build() {
                window.paint_path(path, if alpha < 1. { behind.blend(colour) } else { colour });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cover_radius;

    #[test]
    fn the_cover_swells_with_the_bass_alone() {
        let quiet = cover_radius(&[0.; 48]);
        let mut levels = [0.; 48];
        levels[40] = 1.;
        assert_eq!(cover_radius(&levels), quiet);
        levels[..8].fill(1.);
        assert!(cover_radius(&levels) > quiet);
        assert!(cover_radius(&levels) < 0.35, "room is left for the ring");
    }
}

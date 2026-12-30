//! How the visualiser's styles are painted, from numbers that the engine's
//! `visualizer` works out.
//!
//! This is the desktop app's own code (its `drawing.rs`, and `Ink`, the wave
//! and the simpler styles from its `app.rs`), so that a song looks the same on
//! both. A change here belongs there too.

use std::rc::Rc;

use gpui_kit::*;
use symphh_engine::config::Visualizer;
use symphh_engine::visualizer::{Beats, CellGrid, ascii_bars, ascii_wave, curve, halo, pairs, ridge};

use super::material::{Palette, colour_along};

/// The visualiser's styles and their names, in the order the menu has them.
pub const STYLES: [(Visualizer, &str); 12] = [
    (Visualizer::Ring, "Ring"),
    (Visualizer::RingBands, "Spokes"),
    (Visualizer::Halo, "Halo"),
    (Visualizer::Bars, "Bars"),
    (Visualizer::Line, "Line"),
    (Visualizer::Fill, "Fill"),
    (Visualizer::Wave, "Wave"),
    (Visualizer::Ridges, "Ridges"),
    (Visualizer::Dots, "Dots"),
    (Visualizer::Led, "LED"),
    (Visualizer::AsciiBars, "ASCII bars"),
    (Visualizer::AsciiWave, "ASCII line"),
];

/// How many points each layer of the Wave style has.
pub const WAVE_POINTS: usize = 256;

/// One waveform of the Wave style.
pub struct WaveLayer {
    /// How many samples it shows, and how far back from the newest they end.
    pub span: usize,
    pub back: usize,
    /// How many samples are averaged together; more is smoother.
    pub blur: usize,
    /// Held still on a zero crossing, or left to drift.
    pub lock: bool,
    /// How much of the half-height its loudest point reaches; negative draws
    /// it upside down.
    pub height: f32,
    /// How quickly it follows the sound; higher is twitchier.
    pub pull: f32,
    pub stroke: f32,
    pub opacity: f32,
}

/// The main wave first, then two quieter ones behind it: a looser one with
/// more detail, and an upside-down echo of a moment ago.
pub const WAVE_LAYERS: [WaveLayer; 3] = [
    WaveLayer { span: 2048, back: 0, blur: 96, lock: true, height: 0.7, pull: 16., stroke: 3., opacity: 1. },
    WaveLayer { span: 1536, back: 0, blur: 56, lock: false, height: 0.5, pull: 22., stroke: 2., opacity: 0.5 },
    WaveLayer { span: 2048, back: 2048, blur: 128, lock: true, height: -0.4, pull: 10., stroke: 2., opacity: 0.35 },
];

/// Whether a visualiser style is drawn around the cover.
pub fn is_ring(style: Visualizer) -> bool {
    matches!(style, Visualizer::Ring | Visualizer::RingBands | Visualizer::Halo)
}

/// Whether a visualiser style can be drawn in flowing colours.
pub fn has_flow(style: Visualizer) -> bool {
    use Visualizer::*;
    matches!(style, Line | Ring | RingBands | Halo | Ridges | Dots | Led)
}

/// What the visualisers and the progress bar are drawn with.
#[derive(Clone)]
pub enum Ink {
    Single(Hsla),
    /// Colours that run along the shape and join up at its ends.
    Flow { colours: Rc<[Hsla]>, drift: f32 },
}

impl Ink {
    /// The colour `along` (0..=1) the shape.
    pub fn at(&self, along: f32) -> Hsla {
        match self {
            Ink::Single(colour) => *colour,
            Ink::Flow { colours, drift } => colour_along(colours, along - drift),
        }
    }

    /// The colour of a layer `back` (0..=1) from the front, or up from the
    /// bottom. One colour gets fainter instead.
    pub fn layer(&self, back: f32) -> Hsla {
        match self {
            Ink::Single(colour) => colour.opacity(1. - 0.6 * back),
            Ink::Flow { .. } => self.at(back),
        }
    }

    /// Draw a line through `points`. `behind` is what it is drawn over, for
    /// lines that let some of it through.
    pub fn line(&self, points: &[Point<Pixels>], width: f32, alpha: f32, behind: Hsla, window: &mut Window) {
        // A path has one colour, so a flowing line is drawn in short pieces.
        // Their round ends overlap, which only a solid colour hides.
        const PIECE: usize = 3;
        let last = points.len().saturating_sub(1);
        let (piece, line_cap) = match self {
            Ink::Single(_) => (last.max(1), LineCap::Butt),
            Ink::Flow { .. } => (PIECE, LineCap::Round),
        };
        for start in (0..last).step_by(piece) {
            let end = (start + piece).min(last);
            let options = StrokeOptions { line_width: width, line_cap, ..Default::default() };
            let mut line = PathBuilder::default().with_style(PathStyle::Stroke(options));
            line.move_to(points[start]);
            points[start + 1..=end].iter().for_each(|to| line.line_to(*to));
            let colour = self.at((start + end) as f32 / 2. / last as f32).opacity(alpha);
            if let Ok(path) = line.build() {
                window.paint_path(path, if alpha < 1. { behind.blend(colour) } else { colour });
            }
        }
    }
}

/// How many layers the Halo style has behind each other, and how many frames
/// each is later than the one in front of it.
pub const HALO_LAYERS: usize = 6;
pub const HALO_LAG: usize = 3;
/// How many ridges the Ridges style shows, and how often a new one starts.
pub const RIDGES: usize = 38;
pub const RIDGE_EVERY: f32 = 0.06;

/// What a style needs to know besides the levels of this moment.
#[derive(Clone)]
pub enum Motion {
    None,
    /// The levels of the last moments, newest first.
    Halo(Vec<Vec<f32>>),
    /// The same, with how far the newest has moved on, 0.0 to 1.0, and its number.
    Ridges { past: Vec<Vec<f32>>, part: f32, number: usize },
    /// How many seconds ago the last beats were.
    Beats(Vec<f32>),
    /// The recent high of each column.
    Peaks(Vec<f32>),
}

impl Motion {
    /// Something for the style menu's small pictures to show.
    pub fn sample(style: Visualizer) -> Self {
        let past = |every: f32, count: usize| (0..count).map(|n| sample_levels(n as f32 * every)).collect();
        match style {
            Visualizer::Halo => Motion::Halo(past(0.12, HALO_LAYERS * HALO_LAG)),
            Visualizer::Ridges => Motion::Ridges { past: past(0.5, RIDGES), part: 0.5, number: RIDGES },
            Visualizer::Dots => Motion::Beats(vec![0.45]),
            Visualizer::Led => {
                Motion::Peaks(pairs(&sample_levels(0.)).iter().map(|l| (l + 0.12).min(1.)).collect())
            }
            _ => Motion::None,
        }
    }
}

/// Levels that look like music, the same for the same `moment`.
pub fn sample_levels(moment: f32) -> Vec<f32> {
    (0..48)
        .map(|i| {
            let at = i as f32;
            let hills = (at * 0.42 + moment).sin() * (at * 0.17 - moment * 0.7).cos();
            ((0.42 + 0.5 * hills) * (1. - at / 80.) + 0.18 * (-at / 5.).exp()).clamp(0.05, 1.)
        })
        .collect()
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

/// Left, top, width and height as plain numbers.
fn plain(bounds: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (bounds.origin.x.into(), bounds.origin.y.into(), bounds.size.width.into(), bounds.size.height.into())
}

/// The direction, in radians, of point `i` of `total` set evenly around a
/// circle: the first straight up, the rest clockwise, all of them `turn`
/// further round.
pub fn angle_at(i: usize, total: usize, turn: f32) -> f32 {
    std::f32::consts::TAU * i as f32 / total.max(1) as f32 - std::f32::consts::FRAC_PI_2 + turn
}

/// Closed shapes behind the cover, each showing the sound a moment later than
/// the one in front of it, so that a beat bursts out in colours. `turn` is
/// how far round they have turned, in radians.
pub fn paint_halo(
    past: &[Vec<f32>],
    bounds: Bounds<Pixels>,
    radius: f32,
    turn: f32,
    ink: &Ink,
    p: Palette,
    window: &mut Window,
) {
    // How far each layer looks to its sides; the later ones are rounder.
    const SOFT: [usize; HALO_LAYERS] = [1, 2, 2, 3, 4, 5];
    let (left, top, width, height) = plain(bounds);
    let (cx, cy) = (left + width / 2., top + height / 2.);
    let rim = (radius * 0.035).max(2.);
    let reach = (width.min(height) / 2. - radius - rim).max(8.);
    for layer in (0..HALO_LAYERS).rev() {
        let k = layer as f32;
        let Some(levels) = past.get(layer * HALO_LAG).or(past.last()) else { return };
        let around = halo(levels, SOFT[layer]);
        let mut shape = PathBuilder::fill();
        for (i, level) in around.iter().enumerate() {
            // A sliver of every colour shows even when the sound stands still.
            let rise = (0.035 * k + (0.62 + 0.075 * k) * level.powf(1.1)).min(1.);
            let r = radius + rim + reach * rise;
            let angle = angle_at(i, around.len(), turn);
            let to = at(cx + r * angle.cos(), cy + r * angle.sin());
            if i == 0 { shape.move_to(to) } else { shape.line_to(to) }
        }
        shape.close();
        let colour = if layer == 0 { p.on_surface } else { ink.layer(k / HALO_LAYERS as f32) };
        if let Ok(path) = shape.build() {
            window.paint_path(path, colour);
        }
    }
}

/// Lines behind lines, like a mountain range seen from the front: the nearest
/// is the sound now, and each one behind it a moment longer ago.
pub fn paint_ridges(
    levels: &[f32],
    (past, part, number): (&[Vec<f32>], f32, usize),
    bounds: Bounds<Pixels>,
    ink: &Ink,
    p: Palette,
    window: &mut Window,
) {
    const POINTS: usize = 121;
    /// How many gaps between lines the tallest hill is high.
    const TALL: f32 = 8.;
    let (left, top, width, height) = plain(bounds);
    let wide = (width * 0.94).min(height * 1.7);
    let x0 = left + (width - wide) / 2.;
    let gap = height / (RIDGES as f32 + TALL * 0.8);
    let stroke = (height * 0.0032).clamp(1.2, 5.);
    let x_of = |i: f32| x0 + wide * i / (POINTS - 1) as f32;
    // The lowest free place at every point. What is behind a nearer hill is
    // left out, not painted over, so that anything can be behind the lines.
    let mut free = [f32::MAX; POINTS];
    let now = std::iter::once((levels, 0., number + 1));
    let before = past.iter().take(RIDGES).enumerate().map(|(n, levels)| {
        (levels.as_slice(), n as f32 + part, number.saturating_sub(n))
    });
    for (levels, back, number) in now.chain(before) {
        let base = top + height - stroke - back * gap;
        let line: Vec<f32> = ridge(levels, number, POINTS).into_iter().map(|h| base - h * TALL * gap).collect();
        let mut path = PathBuilder::stroke(px(stroke));
        let mut drawing = false;
        let mut any = false;
        for i in 0..POINTS {
            let above = |i: usize| free[i].min(1e6) - line[i];
            let seen = above(i) > 0.;
            if i > 0 && seen != (above(i - 1) > 0.) {
                // Where it comes out from behind a hill, or goes behind one.
                let (a, b) = (above(i - 1), above(i));
                let t = a / (a - b);
                let edge = at(x_of(i as f32 - 1. + t), line[i - 1] + (line[i] - line[i - 1]) * t);
                if seen { path.move_to(edge) } else { path.line_to(edge) }
                (drawing, any) = (seen, true);
            }
            if seen {
                let to = at(x_of(i as f32), line[i]);
                if drawing { path.line_to(to) } else { path.move_to(to) }
                (drawing, any) = (true, true);
            }
        }
        for (free, y) in free.iter_mut().zip(&line) {
            *free = free.min(*y);
        }
        // Fainter with distance, and gone at the far end before they are dropped.
        let far = back / RIDGES as f32;
        let alpha = (1. - 0.6 * far) * ((1. - far) * 8.).clamp(0., 1.);
        if any && let Ok(path) = path.build() {
            // Thin lines need more light than their colour alone has.
            let colour = ink.layer(far * 0.7).blend(p.on_surface.opacity(0.4));
            window.paint_path(path, colour.opacity(alpha));
        }
    }
}

/// A field of dots that swell from the middle row with the sound, and a ring
/// that runs outwards from the centre with every beat.
pub fn paint_dots(levels: &[f32], beats: &[f32], bounds: Bounds<Pixels>, ink: &Ink, p: Palette, window: &mut Window) {
    let (left, top, width, height) = plain(bounds);
    let columns = levels.len().max(1);
    let pitch = width / columns as f32;
    // An odd number, so that one row is the middle.
    let rows = ((height / pitch) as usize).clamp(3, 35);
    let rows = rows - (1 - rows % 2);
    let half = (rows / 2) as f32;
    let (cx, cy) = (left + width / 2., top + height / 2.);
    let idle = p.on_surface.opacity(0.13);
    for (column, level) in levels.iter().enumerate() {
        let x = left + (column as f32 + 0.5) * pitch;
        let colour = ink.at(column as f32 / columns as f32);
        for row in 0..rows {
            let off = row as f32 - half;
            let lit = (level * (half + 1.) * 1.15 - off.abs() + 0.15).clamp(0., 1.);
            let y = cy + off * pitch;
            let away = (x - cx).hypot(y - cy);
            let wave: f32 = beats
                .iter()
                .map(|age| {
                    let near = 1. - ((away - age * width * 0.62).abs() / (pitch * 2.4)).min(1.);
                    near * (1. - age / Beats::LAST).max(0.)
                })
                .fold(0., f32::max);
            let r = pitch * (0.1 + 0.32 * lit + 0.13 * wave * (1. - lit));
            let dot = Bounds::new(at(x - r, y - r), size(px(2. * r), px(2. * r)));
            let ink = if lit > 0. { idle.blend(colour.opacity(0.25 + 0.75 * lit)) } else { idle };
            let ink = if wave > 0. { ink.blend(colour.opacity(0.55 * wave * (1. - lit))) } else { ink };
            window.paint_quad(fill(dot, ink).corner_radii(px(r)));
        }
    }
}

/// The lights of a hi-fi's level meter, with the recent high of each column.
pub fn paint_led(levels: &[f32], peaks: &[f32], bounds: Bounds<Pixels>, ink: &Ink, p: Palette, window: &mut Window) {
    const ROWS: usize = 28;
    let (left, top, width, height) = plain(bounds);
    let columns = pairs(levels);
    // Lights are wide and low; a very wide window doesn't stretch them.
    let wide = width.min(height * 2.3);
    let (across, down) = (wide / columns.len().max(1) as f32, height / ROWS as f32);
    let (w, h) = (across * 0.82, down * 0.62);
    let x0 = left + (width - wide) / 2. + (across - w) / 2.;
    let unlit = p.on_surface.opacity(0.07);
    for (column, level) in columns.iter().enumerate() {
        let lit = (level * ROWS as f32).round() as usize;
        let peak = peaks.get(column).map_or(0, |peak| (peak * ROWS as f32).round() as usize);
        for row in 0..ROWS {
            let spot = at(x0 + column as f32 * across, top + height - (row + 1) as f32 * down);
            let light = ink.layer(row as f32 / ROWS as f32 * 0.75);
            let colour = if row < lit {
                light
            } else if row + 1 == peak {
                light.blend(p.on_surface.opacity(0.35))
            } else {
                unlit
            };
            window.paint_quad(fill(Bounds::new(spot, size(px(w), px(h))), colour).corner_radii(px(h * 0.3)));
        }
    }
}

/// Draw one of the ASCII visualiser styles into `bounds`: characters as shapes,
/// in cells of whole screen pixels.
pub fn paint_ascii(style: Visualizer, levels: &[f32], bounds: Bounds<Pixels>, ink: Hsla, window: &mut Window) {
    let scale = window.scale_factor();
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width) * scale, f32::from(bounds.size.height) * scale);
    // Everything below counts in screen pixels, from the grid's first cell.
    let place = |grid: &CellGrid| {
        ((left * scale).round() + grid.origin.0 as f32, (top * scale).round() + grid.origin.1 as f32)
    };
    if style == Visualizer::AsciiBars {
        // Bars two characters wide, with one character between them.
        let (grid, rows) = CellGrid::fill(width, height, (levels.len() * 3).saturating_sub(1), 24..=40);
        let (x0, y0) = place(&grid);
        let (wide, high) = grid.cell;
        // A hair between the rows, which is what makes them characters.
        let gap = if high >= 6 { (high / 12).max(1) } else { 0 };
        for (n, eighths) in ascii_bars(levels, rows).into_iter().enumerate() {
            let x = x0 + (n as i32 * 3 * wide) as f32;
            for row in 0..eighths.div_ceil(8) {
                let filled = (eighths - row * 8).min(8) as f32 / 8.;
                let tall = ((high - gap) as f32 * filled).round().max(1.);
                let foot = y0 + ((rows - row) as i32 * high) as f32;
                let block = Bounds::new(
                    point(px(x / scale), px((foot - tall) / scale)),
                    size(px((2 * wide) as f32 / scale), px(tall / scale)),
                );
                window.paint_quad(fill(block, ink));
            }
        }
        return;
    }
    // The same smooth curve the Line style draws, in characters: steady from
    // frame to frame, unlike a raw waveform.
    let centred: Vec<f32> = curve(levels, 2, false).iter().map(|level| level * 2. - 1.).collect();
    let (grid, rows) = CellGrid::fill(width, height, centred.len(), 24..=40);
    let (x0, y0) = place(&grid);
    let (wide, high) = (grid.cell.0 as f32, grid.cell.1 as f32);
    let thick = (high * 0.11).round().max(1.);
    for (row, line) in ascii_wave(&centred, rows).iter().enumerate() {
        for (column, character) in line.chars().enumerate() {
            let (x, y) = (x0 + column as f32 * wide, y0 + row as f32 * high);
            let mut block = |x: f32, y: f32, w: f32, h: f32| {
                let at = Bounds::new(point(px(x / scale), px(y / scale)), size(px(w / scale), px(h / scale)));
                window.paint_quad(fill(at, ink));
            };
            match character {
                '-' => block(x + (wide * 0.1).round(), y + ((high - thick) / 2.).round(), (wide * 0.8).round().max(1.), thick),
                '|' => block(x + ((wide - thick) / 2.).round(), y, thick, high),
                '/' | '\\' => {
                    let (from, to) = if character == '/' { (high, 0.) } else { (0., high) };
                    let mut slash = PathBuilder::stroke(px(thick / scale));
                    slash.move_to(point(px(x / scale), px((y + from) / scale)));
                    slash.line_to(point(px((x + wide) / scale), px((y + to) / scale)));
                    if let Ok(path) = slash.build() {
                        window.paint_path(path, ink);
                    }
                }
                _ => {}
            }
        }
    }
}

/// How far the styles drawn around the cover are turned: by `turn` when
/// rotation is switched on, and not at all otherwise, which leaves them
/// upright and the same on both sides.
pub fn ring_turn(rotate: bool, turn: f32) -> f32 {
    if rotate { turn } else { 0. }
}

/// Draw one of the drawn (non-ASCII) visualiser styles into `bounds`.
fn paint_visualizer(
    style: Visualizer,
    levels: &[f32],
    bounds: Bounds<Pixels>,
    radius: f32,
    // How far the circular styles have turned, in radians.
    turn: f32,
    ink: &Ink,
    p: Palette,
    window: &mut Window,
) {
    let n = levels.len().max(1);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let at = |x: f32, y: f32| point(px(x), px(y));
    match style {
        Visualizer::Bars => {
            let slot = width / n as f32;
            let bar = (slot * 0.62).max(2.);
            for (i, level) in levels.iter().enumerate() {
                let tall = (level * height).max(bar.min(6.));
                let x = left + i as f32 * slot + (slot - bar) / 2.;
                let rect = Bounds::new(at(x, top + height - tall), size(px(bar), px(tall)));
                window.paint_quad(fill(rect, p.primary).corner_radii(px(bar / 2.)));
            }
        }
        Visualizer::Line | Visualizer::Fill => {
            // A smooth curve through the bands instead of straight joins.
            let levels = &curve(levels, 8, false);
            let n = levels.len().max(1);
            let x_of = |i: usize| left + width * i as f32 / (n - 1).max(1) as f32;
            let y_of = |level: f32| top + height - 3. - level * (height - 6.);
            if style == Visualizer::Fill {
                let mut area = PathBuilder::fill();
                area.move_to(at(left, top + height));
                for (i, level) in levels.iter().enumerate() {
                    area.line_to(at(x_of(i), y_of(*level)));
                }
                area.line_to(at(left + width, top + height));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, p.primary.opacity(0.3));
                }
            }
            let points: Vec<_> = levels.iter().enumerate().map(|(i, level)| at(x_of(i), y_of(*level))).collect();
            ink.line(&points, 3., 1., p.surface, window);
        }
        Visualizer::Wave => {
            // Here `levels` holds the layers' waveforms, -1.0..=1.0 around the
            // middle, one after another. The faint ones are drawn first.
            let mid = top + height / 2.;
            let rest = Bounds::new(at(left, mid - 0.5), size(px(width), px(1.)));
            window.paint_quad(fill(rest, p.outline_variant));
            for (layer, wave) in WAVE_LAYERS.iter().zip(levels.chunks(WAVE_POINTS)).rev() {
                let mut line = PathBuilder::stroke(px(layer.stroke));
                for (i, value) in wave.iter().enumerate() {
                    let x = left + width * i as f32 / (wave.len() - 1).max(1) as f32;
                    let to = at(x, mid - value.clamp(-1., 1.) * (height / 2. - 4.));
                    if i == 0 { line.move_to(to) } else { line.line_to(to) }
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, ink.at(0.5).opacity(layer.opacity));
                }
            }
        }
        Visualizer::Ring | Visualizer::RingBands => {
            let (cx, cy) = (left + width / 2., top + height / 2.);
            // The loudest the ring may reach is the edge of the drawing.
            let reach = (width.min(height) / 2. - radius - 10.).max(12.);
            // Mirror the bands so the ring is symmetric left to right, and
            // smooth them into many more points than there are bands.
            let mirrored: Vec<f32> = levels.iter().chain(levels.iter().rev()).copied().collect();
            let around = curve(&mirrored, 3, true);
            let total = around.len();
            // Quiet detail is lifted so the ring is never a bare circle.
            let lift = |level: f32| level.powf(0.7);
            let spot = |i: usize, r: f32| {
                let angle = angle_at(i, total, turn);
                at(cx + r * angle.cos(), cy + r * angle.sin())
            };
            if style == Visualizer::Ring {
                // A soft filled halo under the line, then the line itself.
                let outline = |extra: f32| -> Vec<Point<Pixels>> {
                    (0..total).map(|i| spot(i, radius + 8. + lift(around[i]) * reach * extra)).collect()
                };
                let mut halo = PathBuilder::fill();
                for (i, to) in outline(1.).into_iter().enumerate() {
                    if i == 0 { halo.move_to(to) } else { halo.line_to(to) }
                }
                halo.close();
                if let Ok(path) = halo.build() {
                    window.paint_path(path, p.primary.opacity(0.16));
                }
                // An echo of the shape closer in gives it depth.
                let behind = p.surface.blend(p.primary.opacity(0.16));
                for (extra, width, alpha) in [(0.55, 2., 0.45), (1., 3., 1.)] {
                    let mut points = outline(extra);
                    points.extend(points.first().copied());
                    ink.line(&points, width, alpha, behind, window);
                }
            } else {
                // Spokes: every other point, each a rounded bar growing outwards,
                // with a short echo of itself pointing inwards.
                for i in (0..total).step_by(2) {
                    let level = lift(around[i]);
                    let mut spoke = PathBuilder::stroke(px(4.));
                    spoke.move_to(spot(i, radius + 8.));
                    spoke.line_to(spot(i, radius + 12. + level * reach));
                    if let Ok(path) = spoke.build() {
                        window.paint_path(path, ink.at(i as f32 / total as f32).opacity(0.55 + 0.45 * level));
                    }
                }
            }
        }
        // Each has its own painter.
        Visualizer::Halo | Visualizer::Ridges | Visualizer::Dots | Visualizer::Led => {}
        Visualizer::AsciiBars | Visualizer::AsciiWave => {}
    }
}

/// Everything there is to know to draw a visualiser style.
#[derive(Clone)]
pub struct Drawing {
    pub style: Visualizer,
    pub levels: Vec<f32>,
    pub motion: Motion,
    pub ink: Ink,
    /// How far the styles drawn around the cover have turned, in radians.
    pub turn: f32,
    pub p: Palette,
}

impl Drawing {
    /// Size of the cover in the middle of a ring style, as a share of the
    /// drawing's shorter side. It swells with the bass.
    pub fn cover_radius(&self) -> f32 {
        let bass = self.levels.iter().take(8).sum::<f32>() / 8.;
        if self.style == Visualizer::Halo { 0.29 * (1. + 0.12 * bass) } else { 0.3 * (1. + 0.08 * bass) }
    }

    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let Self { style, levels, motion, ink, turn, p } = self;
        let radius = f32::from(bounds.size.width.min(bounds.size.height)) * self.cover_radius();
        match motion {
            Motion::Halo(past) => paint_halo(past, bounds, radius, *turn, ink, *p, window),
            Motion::Ridges { past, part, number } => {
                paint_ridges(levels, (past, *part, *number), bounds, ink, *p, window)
            }
            Motion::Beats(ages) => paint_dots(levels, ages, bounds, ink, *p, window),
            Motion::Peaks(peaks) => paint_led(levels, peaks, bounds, ink, *p, window),
            Motion::None if matches!(style, Visualizer::AsciiBars | Visualizer::AsciiWave) => {
                paint_ascii(*style, levels, bounds, p.primary, window)
            }
            Motion::None => paint_visualizer(*style, levels, bounds, radius, *turn, ink, *p, window),
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::angle_at;

    #[test]
    fn a_ring_starts_at_the_top_and_turns_by_what_it_is_given() {
        use std::f32::consts::{FRAC_PI_2, TAU};
        assert_eq!(angle_at(0, 8, 0.), -FRAC_PI_2, "straight up");
        assert!(angle_at(2, 8, 0.).abs() < 1e-6, "a quarter of the way round points right");
        assert!((angle_at(0, 8, 0.5) - (0.5 - FRAC_PI_2)).abs() < 1e-6);
        assert!((angle_at(8, 8, 0.) - angle_at(0, 8, 0.) - TAU).abs() < 1e-5, "once round");
    }
}

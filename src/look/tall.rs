//! Two styles of the visualiser that only the phone has, made for a screen
//! that is higher than it is wide. The other twelve are in `drawing`.

use std::f32::consts::{PI, TAU};

use gpui_kit::*;

use super::drawing::{Ink, WAVE_LAYERS, WAVE_POINTS};
use super::material::Palette;

/// How many frames of the tunnel there are at a time.
pub const FRAMES: usize = 13;

/// The sound itself, from the top of the screen to the bottom: the desktop's
/// Wave on end. `wave` holds the layers' waveforms, one after another.
pub fn paint_wave(wave: &[f32], bounds: Bounds<Pixels>, ink: &Ink, p: Palette, window: &mut Window) {
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let middle = left + width / 2.;
    // The faint ones first.
    for (layer, wave) in WAVE_LAYERS.iter().zip(wave.chunks(WAVE_POINTS)).rev() {
        let last = (wave.len().max(2) - 1) as f32;
        let spot = |(i, value): (usize, &f32)| {
            point(px(middle + value.clamp(-1., 1.) * (width / 2. - 6.)), px(top + height * i as f32 / last))
        };
        let points: Vec<_> = wave.iter().enumerate().map(spot).collect();
        if layer.opacity == 1. {
            ink.line(&points, layer.stroke + 1., 1., p.surface, window);
            continue;
        }
        // In one piece and one colour, so that what is behind shows through.
        let mut line = PathBuilder::stroke(px(layer.stroke + 1.));
        for (n, spot) in points.into_iter().enumerate() {
            if n == 0 { line.move_to(spot) } else { line.line_to(spot) }
        }
        if let Ok(path) = line.build() {
            window.paint_path(path, ink.at(0.5).opacity(layer.opacity));
        }
    }
}

/// The cover's frame, flying towards whoever looks. `flight` counts the
/// frames that have set out so far, `half` is half the cover's side.
pub fn paint_tunnel(levels: &[f32], flight: f32, half: f32, bounds: Bounds<Pixels>, ink: &Ink, window: &mut Window) {
    let centre = bounds.center();
    let newest = flight.floor();
    // Finer in the small picture that the menu shows.
    let fine = (half / 40.).clamp(0.25, 1.);
    // The furthest away from the cover first, so that nearer ones lie on top.
    for back in (0..FRAMES).rev() {
        let number = newest - back as f32;
        let gone = (flight - number) / FRAMES as f32;
        // Each has a pitch of its own, which it swells with.
        let level = levels.get((number.rem_euclid(24.)) as usize).copied().unwrap_or(0.);
        let across = half * (gone * 1.9).exp() * (1. + 0.12 * level);
        let down = across * (1. + 0.9 * gone);
        // They come out from behind the cover, and are gone at the end.
        let seen = (gone * 14.).min(1.) * (1. - gone).powf(0.7);
        let turned = gone * 0.55 + 0.1 * (flight * 0.13).sin();
        let mut frame = PathBuilder::stroke(px((1.5 + 2. * gone + 5. * level) * fine));
        for (n, spot) in outline(across, down, across * 0.28, turned).into_iter().enumerate() {
            let spot = centre + point(px(spot.0), px(spot.1));
            if n == 0 { frame.move_to(spot) } else { frame.line_to(spot) }
        }
        frame.close();
        if let Ok(path) = frame.build() {
            window.paint_path(path, ink.at(number * 0.07).opacity(seen.clamp(0., 1.)));
        }
    }
}

/// The points round a box with round corners, `across` and `down` from its
/// middle, turned by `turned`.
fn outline(across: f32, down: f32, corner: f32, turned: f32) -> Vec<(f32, f32)> {
    const STEPS: usize = 7;
    let corner = corner.min(across).min(down);
    let middles = [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)];
    let (sin, cos) = turned.sin_cos();
    let round = |(n, (x, y)): (usize, (f32, f32))| {
        (0..=STEPS).map(move |step| {
            let angle = (n as f32 * PI / 2. + step as f32 / STEPS as f32 * PI / 2.) % TAU;
            let x = x * (across - corner) + corner * angle.cos();
            let y = y * (down - corner) + corner * angle.sin();
            (x * cos - y * sin, x * sin + y * cos)
        })
    };
    middles.into_iter().enumerate().flat_map(round).collect()
}

#[cfg(test)]
mod tests {
    use super::outline;

    #[test]
    fn a_frame_is_as_large_as_it_is_told() {
        let points = outline(50., 80., 10., 0.);
        let most = |of: fn(&(f32, f32)) -> f32| points.iter().map(of).fold(0f32, |top, v| top.max(v.abs()));
        assert!((most(|p| p.0) - 50.).abs() < 0.01);
        assert!((most(|p| p.1) - 80.).abs() < 0.01);
        assert!(points.iter().all(|(x, y)| x.abs() < 49.9 || y.abs() < 79.9), "its corners are round");
    }
}

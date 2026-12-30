//! The equaliser's ten bands: bars that a finger moves up and down, with a
//! line through them that shows the curve they make.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::player::{EQ_BANDS, EQ_RANGE};

use super::material::Palette;
use super::touch::{Grasp, Hold, held};

/// In what steps a finger sets them, in decibels.
const STEP: f32 = 0.5;
/// What a bar keeps free over and under itself, for its handle.
const END: f32 = 8.;

/// The finger on one of them.
#[derive(Clone, Copy)]
struct Held {
    band: usize,
    /// Where it came down, and what the band was at then.
    from: f32,
    gain: f32,
}

/// Who has hold of which band. The page keeps it.
#[derive(Clone, Default)]
pub struct Bands {
    grasp: Grasp,
    held: Rc<Cell<Option<Held>>>,
}

/// The band a finger is nearest to.
fn nearest(x: f32, wide: f32) -> usize {
    let count = EQ_BANDS.len();
    ((x / wide.max(1.) * count as f32).max(0.) as usize).min(count - 1)
}

/// What a band is at after a finger went `down` pixels, on bars this `high`.
fn moved(gain: f32, down: f32, high: f32) -> f32 {
    let gain = gain - down / high.max(1.) * EQ_RANGE * 2.;
    ((gain / STEP).round() * STEP).clamp(-EQ_RANGE, EQ_RANGE)
}

/// "31", "1k".
fn called(hz: f32) -> String {
    if hz >= 1000. { format!("{}k", hz / 1000.) } else { format!("{hz}") }
}

/// Lines to go through all of `points` in a smooth curve.
fn curve(points: &[Point<Pixels>], width: Pixels) -> Option<Path> {
    let mut path = PathBuilder::stroke(width);
    path.move_to(*points.first()?);
    for pair in points.windows(2) {
        let middle = (pair[0].x + pair[1].x) / 2.;
        path.cubic_bezier_to(pair[1], point(middle, pair[0].y), point(middle, pair[1].y));
    }
    path.build().ok()
}

/// `on` gets the band, what it is to be at, and whether the finger was lifted.
/// Where a finger comes down nothing jumps: it moves the band on from where
/// that is.
pub fn bands(
    state: &Bands,
    gains: [f32; 10],
    on: bool,
    high: f32,
    p: Palette,
    set: impl Fn(usize, f32, bool, &mut Window, &mut App) + 'static,
) -> Div {
    let Bands { grasp, held: finger } = state.clone();
    let holds = finger.get().map(|held| held.band);
    let strength = if on { 1. } else { 0.4 };
    let picture = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let (left, top) = (bounds.origin.x, bounds.origin.y + px(END));
            let (wide, high) = (f32::from(bounds.size.width), f32::from(bounds.size.height) - END * 2.);
            for part in [0., 0.5, 1.] {
                let line = Bounds::new(point(left, top + px(high * part) - px(0.5)), size(px(wide), px(1.)));
                window.paint_quad(fill(line, p.outline_variant.opacity(0.6)));
            }
            let step = wide / gains.len() as f32;
            let place = |n: usize| {
                let part = 0.5 - gains[n] / (EQ_RANGE * 2.);
                point(left + px(step * (n as f32 + 0.5)), top + px(high * part))
            };
            let points: Vec<_> = (0..gains.len()).map(place).collect();
            let middle = top + px(high / 2.);
            let colour = p.primary.opacity(strength);
            for at in &points {
                let bar = |from: Pixels, to: Pixels| Bounds::new(point(at.x - px(2.), from), size(px(4.), to - from));
                window.paint_quad(fill(bar(top, top + px(high)), p.surface_container_highest).corner_radii(px(2.)));
                window.paint_quad(fill(bar(at.y.min(middle), at.y.max(middle)), colour));
            }
            if let Some(line) = curve(&points, px(2.)) {
                window.paint_path(line, p.primary.opacity(0.35 * strength));
            }
            for (n, at) in points.iter().enumerate() {
                let (wide, high) = if holds == Some(n) { (28., 12.) } else { (22., 8.) };
                let handle = Bounds::new(point(at.x - px(wide / 2.), at.y - px(high / 2.)), size(px(wide), px(high)));
                window.paint_quad(fill(handle, colour).corner_radii(px(high / 2.)));
            }
        },
    )
    .size_full();
    let layer = held(
        &grasp,
        |_, _| true,
        move |hold, at, bounds, window, cx| {
            let high = f32::from(bounds.size.height) - END * 2.;
            match hold {
                Hold::Down => {
                    let band = nearest(f32::from(at.x - bounds.left()), f32::from(bounds.size.width));
                    finger.set(Some(Held { band, from: f32::from(at.y), gain: gains[band] }));
                    window.refresh();
                }
                Hold::Moved => {
                    if let Some(held) = finger.get() {
                        set(held.band, moved(held.gain, f32::from(at.y) - held.from, high), false, window, cx);
                    }
                }
                Hold::Up => {
                    if let Some(held) = finger.take() {
                        set(held.band, moved(held.gain, f32::from(at.y) - held.from, high), true, window, cx);
                    }
                }
                Hold::Lost => {
                    if let Some(held) = finger.take() {
                        set(held.band, held.gain, true, window, cx);
                    }
                }
            }
        },
    );
    let words = |text: String, n: usize, quiet: Hsla| {
        div()
            .flex_1()
            .min_w_0()
            .text_center()
            .whitespace_nowrap()
            .text_size(px(11.))
            .line_height(px(16.))
            .text_color(if holds == Some(n) { p.primary } else { quiet })
            .child(text)
    };
    let said = |n: usize| {
        let gain = gains[n];
        if gain == 0. { "0".into() } else { format!("{gain:+}").replace('-', "−") }
    };
    let quiet = p.on_surface_variant;
    v_flex()
        .w_full()
        .child(div().flex().w_full().children((0..gains.len()).map(|n| words(said(n), n, quiet.opacity(strength)))))
        .child(div().relative().w_full().h(px(high)).child(picture).child(layer))
        .child(div().flex().w_full().children(EQ_BANDS.iter().enumerate().map(|(n, &hz)| words(called(hz), n, quiet))))
}

#[cfg(test)]
mod tests {
    use super::{called, moved, nearest};

    #[test]
    fn a_finger_has_hold_of_the_band_it_is_over() {
        assert_eq!([nearest(-5., 300.), nearest(10., 300.), nearest(31., 300.), nearest(299., 300.), nearest(400., 300.)], [0, 0, 1, 9, 9]);
    }

    #[test]
    fn up_is_louder_and_the_ends_hold() {
        assert_eq!(moved(0., 0., 240.), 0.);
        assert_eq!(moved(0., -10., 240.), 1.);
        assert_eq!(moved(2., 5., 240.), 1.5);
        assert_eq!((moved(0., -999., 240.), moved(0., 999., 240.)), (12., -12.));
    }

    #[test]
    fn thousands_are_said_shortly() {
        assert_eq!([called(31.), called(500.), called(1000.), called(16000.)], ["31", "500", "1k", "16k"]);
    }
}

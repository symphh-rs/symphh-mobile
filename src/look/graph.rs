//! The curve of the equaliser's free bands: a point for each band, which a
//! finger moves to another frequency and up and down.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::equaliser::{self, Band, GAIN, HZ};

use super::material::Palette;
use super::touch::{Grasp, Hold, held};

/// How many points the curve is drawn through.
const POINTS: usize = 150;
/// How far from a band's point a finger still has hold of it. Beside them all
/// it scrolls the page.
const REACH: f32 = 34.;
/// In what steps a finger sets the gain, in decibels.
const STEP: f32 = 0.1;

/// The finger on one of them.
#[derive(Clone, Copy)]
struct Held {
    n: usize,
    /// Where it came down, and how the band was then.
    from: Point<Pixels>,
    band: Band,
    /// The most decibels that showed. While it moves the page stays the same.
    most: f32,
}

/// Who has hold of which band, and which one was last. The page keeps it.
#[derive(Clone, Default)]
pub struct Graph {
    grasp: Grasp,
    held: Rc<Cell<Option<Held>>>,
    pub chosen: Rc<Cell<usize>>,
    /// The strip with a button for each band, and which of them it was moved
    /// to last.
    pub strip: ScrollHandle,
    shown: Rc<Cell<Option<usize>>>,
}

impl Graph {
    /// Have the strip show the button at `place`, once for each time that
    /// another one is chosen, so that it can be moved away from there.
    pub fn show(&self, place: usize) {
        if self.shown.replace(Some(place)) != Some(place) {
            self.strip.scroll_to_item(place);
        }
    }
}

/// How far along a frequency stands, 0..=1, by how far apart they sound.
pub fn part_of(hz: f32) -> f32 {
    ((hz / HZ.0).ln() / (HZ.1 / HZ.0).ln()).clamp(0., 1.)
}

/// The frequency there, to a number that can be said.
pub fn hz_at(part: f32) -> f32 {
    let hz = HZ.0 * (HZ.1 / HZ.0).powf(part.clamp(0., 1.));
    let step = match hz {
        low if low < 200. => 1.,
        low if low < 1000. => 5.,
        middle if middle < 5000. => 10.,
        _ => 50.,
    };
    ((hz / step).round() * step).clamp(HZ.0, HZ.1)
}

/// "105", "3.1k".
pub fn called(hz: f32) -> String {
    if hz >= 1000. { format!("{}k", (hz / 100.).round() / 10.) } else { format!("{}", hz.round()) }
}

/// How many decibels up and down there have to be room for.
fn most_of(bands: &[Band], curve: &[f32]) -> f32 {
    let highest = bands.iter().map(|band| band.gain).chain(curve.iter().copied()).fold(0f32, |most, db| most.max(db.abs()));
    if highest <= 12. { 12. } else { GAIN.1 }
}

/// Where each band's point stands on a picture of this size.
fn places(bands: &[Band], most: f32, size: Size<Pixels>) -> Vec<Point<Pixels>> {
    let at = |band: &Band| {
        let down = 0.5 - (band.gain / most).clamp(-1., 1.) / 2.;
        point(size.width * part_of(band.hz), size.height * down)
    };
    bands.iter().map(at).collect()
}

/// The band whose point is nearest, if one is near enough. The chosen one
/// comes first where several lie on each other.
fn nearest(places: &[Point<Pixels>], at: Point<Pixels>, chosen: usize) -> Option<usize> {
    let far = |n: usize| {
        let by = places[n] - at;
        f32::from(by.x).hypot(f32::from(by.y)) - if n == chosen { REACH / 3. } else { 0. }
    };
    let n = (0..places.len()).min_by(|a, b| far(*a).total_cmp(&far(*b)))?;
    (far(n) <= REACH).then_some(n)
}

/// How a band is after the finger went `by` on a picture of this size.
fn moved(held: &Held, by: Point<Pixels>, size: Size<Pixels>) -> Band {
    let aside = f32::from(by.x) / f32::from(size.width).max(1.);
    // Going straight up leaves the frequency what it was, to the last digit.
    let hz = if aside == 0. { held.band.hz } else { hz_at(part_of(held.band.hz) + aside) };
    let gain = held.band.gain - f32::from(by.y) / f32::from(size.height).max(1.) * held.most * 2.;
    let gain = ((gain / STEP).round() * STEP).clamp(-held.most, held.most);
    Band { hz, gain, ..held.band }
}

/// `on` gets a band's place among all, what it is to be, and whether the
/// finger was lifted.
pub fn graph(
    state: &Graph,
    bands: &[Band],
    on: bool,
    high: Pixels,
    p: Palette,
    set: impl Fn(usize, Band, bool, &mut Window, &mut App) + 'static,
) -> Div {
    let at = equaliser::spread(POINTS);
    let curve = equaliser::curve(bands, &at);
    let holds = state.held.get();
    let chosen = state.chosen.get().min(bands.len().saturating_sub(1));
    let alone = bands.get(chosen).map(|band| equaliser::curve(&[*band], &at)).unwrap_or_default();
    let most = holds.map_or_else(|| most_of(bands, &curve), |held| held.most);
    let strength = if on { 1. } else { 0.4 };

    let shown = bands.to_vec();
    let picture = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let (left, top, size) = (bounds.origin.x, bounds.origin.y, bounds.size);
            let y = |db: f32| top + size.height * (0.5 - (db / most).clamp(-1., 1.) / 2.);
            let x = |n: usize| left + size.width * (n as f32 / (POINTS - 1) as f32);
            let line = p.outline_variant;
            for (db, clear) in [(most, 0.35), (most / 2., 0.35), (0., 0.9), (-most / 2., 0.35), (-most, 0.35)] {
                let across = Bounds::new(point(left, y(db) - px(0.5)), gpui_kit::size(size.width, px(1.)));
                window.paint_quad(fill(across, line.opacity(clear)));
            }
            for hz in [50., 100., 200., 500., 1000., 2000., 5000., 10_000.] {
                let up = Bounds::new(point(left + size.width * part_of(hz) - px(0.5), top), gpui_kit::size(px(1.), size.height));
                window.paint_quad(fill(up, line.opacity(0.35)));
            }
            let colour = p.primary.opacity(strength);
            let mut under = |curve: &[f32], clear: f32| {
                let mut area = PathBuilder::fill();
                area.move_to(point(left, y(0.)));
                curve.iter().enumerate().for_each(|(n, db)| area.line_to(point(x(n), y(*db))));
                area.line_to(point(left + size.width, y(0.)));
                area.close();
                if let Ok(area) = area.build() {
                    window.paint_path(area, p.primary.opacity(clear * strength));
                }
            };
            under(&curve, 0.16);
            under(&alone, 0.2);
            let mut over = PathBuilder::stroke(px(2.5));
            for (n, db) in curve.iter().enumerate() {
                let to = point(x(n), y(*db));
                if n == 0 { over.move_to(to) } else { over.line_to(to) }
            }
            if let Ok(over) = over.build() {
                window.paint_path(over, colour);
            }
            let places = places(&shown, most, size);
            let mut dot = |at: Point<Pixels>, wide: f32, colour: Hsla| {
                let corner = point(left + at.x - px(wide / 2.), top + at.y - px(wide / 2.));
                let round = Bounds::new(corner, gpui_kit::size(px(wide), px(wide)));
                window.paint_quad(fill(round, colour).corner_radii(px(wide / 2.)));
            };
            for (_, at) in places.iter().enumerate().filter(|(n, _)| *n != chosen) {
                dot(*at, 14., p.surface_container_low);
                dot(*at, 10., colour);
            }
            if let Some(at) = places.get(chosen) {
                let wide = if holds.is_some() { 28. } else { 22. };
                dot(*at, wide, colour);
                dot(*at, wide - 9., if on { p.on_primary } else { p.surface_container_low });
            }
        },
    )
    .size_full();

    let layer = held(
        &state.grasp,
        {
            let bands = bands.to_vec();
            move |at, bounds| nearest(&places(&bands, most, bounds.size), at - bounds.origin, chosen).is_some()
        },
        {
            let (bands, finger, last) = (bands.to_vec(), state.held.clone(), state.chosen.clone());
            move |hold, at, bounds, window, cx| match hold {
                Hold::Down => {
                    let Some(n) = nearest(&places(&bands, most, bounds.size), at - bounds.origin, chosen) else { return };
                    last.set(n);
                    finger.set(Some(Held { n, from: at, band: bands[n], most }));
                    window.refresh();
                }
                Hold::Moved => {
                    if let Some(held) = finger.get() {
                        set(held.n, moved(&held, at - held.from, bounds.size), false, window, cx);
                    }
                }
                Hold::Up => {
                    if let Some(held) = finger.take() {
                        set(held.n, moved(&held, at - held.from, bounds.size), true, window, cx);
                        window.refresh();
                    }
                }
                Hold::Lost => {
                    if let Some(held) = finger.take() {
                        set(held.n, held.band, true, window, cx);
                        window.refresh();
                    }
                }
            }
        },
    );

    let small = |text: String| {
        div().text_size(px(10.5)).line_height(px(14.)).whitespace_nowrap().text_color(p.on_surface_variant).child(text)
    };
    const WORD: f32 = 40.;
    let hertz = [20., 50., 100., 200., 500., 1000., 2000., 5000., 10_000., 20_000.].map(|hz| {
        small(called(hz)).absolute().top_0().left(relative(part_of(hz))).ml(px(-WORD / 2.)).w(px(WORD)).text_center()
    });
    v_flex()
        .w_full()
        .gap(px(5.))
        .child(
            div()
                .relative()
                .w_full()
                .h(high)
                .child(small(format!("+{most} dB")).absolute().top(px(3.)).left(px(3.)))
                .child(small(format!("−{most} dB")).absolute().bottom(px(3.)).left(px(3.)))
                .child(picture)
                .child(layer),
        )
        .child(div().relative().w_full().h(px(14.)).children(hertz))
}

#[cfg(test)]
mod tests {
    use super::{Band, Held, called, hz_at, most_of, moved, nearest, part_of, places};
    use gpui_kit::{point, px, size};

    #[test]
    fn a_frequency_comes_back_from_its_place() {
        for hz in [20., 105., 440., 1000., 3070., 10_000., 20_000.] {
            assert_eq!(hz_at(part_of(hz)), hz);
        }
        assert_eq!((hz_at(-1.), hz_at(2.)), (20., 20_000.));
        assert_eq!([105., 1000., 3071., 16_000.].map(called), ["105", "1k", "3.1k", "16k"]);
    }

    #[test]
    fn a_finger_takes_the_band_it_is_on() {
        let bands = [Band::peak(100., 6., 1.), Band::peak(10_000., 0., 1.), Band::peak(10_000., 0., 2.)];
        let there = places(&bands, 12., size(px(300.), px(200.)));
        assert_eq!(there[0], point(px(300. * part_of(100.)), px(50.)));
        assert_eq!(nearest(&there, there[0] + point(px(9.), px(9.)), 0), Some(0));
        assert_eq!(nearest(&there, there[1], 2), Some(2), "of two on one place the chosen one");
        assert_eq!(nearest(&there, there[1], 0), Some(1));
        assert_eq!(nearest(&there, point(px(150.), px(190.)), 0), None, "beside them the page scrolls");
        assert_eq!(nearest(&[], point(px(0.), px(0.)), 0), None);
    }

    #[test]
    fn a_band_goes_where_the_finger_goes() {
        let picture = size(px(300.), px(240.));
        let held = Held { n: 0, from: point(px(0.), px(0.)), band: Band::peak(3071., 2., 1.4), most: 12. };
        assert_eq!(moved(&held, point(px(0.), px(-10.)), picture), Band::peak(3071., 3., 1.4));
        assert_eq!(moved(&held, point(px(-100.), px(0.)), picture).hz, 305.);
        assert_eq!(moved(&held, point(px(999.), px(999.)), picture), Band::peak(20_000., -12., 1.4));
    }

    #[test]
    fn there_is_room_for_what_is_loud() {
        assert_eq!(most_of(&[Band::peak(100., 6., 1.)], &[5.]), 12.);
        assert_eq!(most_of(&[Band::peak(100., -14., 1.)], &[]), 20.);
        assert_eq!(most_of(&[], &[13.]), 20.);
    }
}

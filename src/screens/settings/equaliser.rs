//! The equaliser: ten bands in fixed places, or as many as are liked anywhere,
//! the curves they can be set to at once, and what goes with them.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::equaliser::{Band, GAIN, Q, Shape};
use symphh_engine::player::{EQ_PRESETS, Effects};

use super::Card;
use super::sound::decibels;
use crate::look::bands;
use crate::look::graph::{self, called, hz_at, part_of};
use crate::look::material::Palette;
use crate::look::parts;
use crate::look::slider::{self, Scale};
use crate::phone;
use crate::screens::setting::{Rows, row, spread};
use crate::screens::{Page, Sheet};
use crate::session::{Curve, Session};

const PREAMP: Scale = Scale::new(-24., 12., 0.5);
const BALANCE: Scale = Scale::new(-100., 100., 5.);
/// Along the frequencies as they are heard, in steps of a quarter semitone.
const ALONG: Scale = Scale::new(0., 1., 0.002);
const RAISES: Scale = Scale::new(GAIN.0, GAIN.1, 0.1);
/// Tenfold with each whole step: Q goes from 0.1 to 10.
const WIDTH: Scale = Scale::new(0., 2., 0.02);
/// How high the bars are, and the free bands' curve.
const HIGH: f32 = 216.;
const GRAPH: Pixels = px(212.);
/// The room at the sides of a card.
const CARD: Pixels = px(16.);
/// How many curves stand beside each other.
const ACROSS: usize = 3;

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let effects = &session.settings.playback.effects;
    let (free, balance) = (effects.parametric, (effects.balance * 100.).round());
    let too_loud = effects.raises();
    let kinds = [("Graphic", false), ("Parametric", true)];
    let first = Card::new()
        .line(
            "Equaliser on off",
            rows.switch("eq-on", "Equaliser", None, effects.eq_on, p, |session, on, cx| {
                session.change_settings(|settings| settings.playback.effects.eq_on = on, cx)
            }),
        )
        .line_if(phone::HAS_MORE, "Remember for these headphones each per device", || {
            let about = SharedString::from(session.ears());
            let state = parts::toggle(session.own.per_ears, p).into_any_element();
            let on = !session.own.per_ears;
            row("One for each pair of headphones", Some(about), Some(state), p)
                .id("per-ears")
                .active(|row| row.opacity(0.7))
                .on_click(rows.tapped(move |session, cx| session.tune_each(on, cx)))
                .into_any_element()
        })
        .line(
            "Graphic parametric kind",
            div().py(px(6.)).child(rows.pills("eq-kind", &kinds, free, true, p, |session, free, cx| session.free_bands(free, cx))),
        );
    let first = match free {
        true => first.line("Equaliser bands parametric frequency gain width q peak shelf", draw_free(rows, effects, p)),
        false => first.line("Equaliser bands bass treble hertz", draw_ten(rows, effects, p)),
    };
    let curves = Card::named(if free { "Your curves" } else { "Curves" });
    vec![
        first,
        Card::named("Made for your headphones")
            .line(
                "Find your headphones AutoEq profiles earphones IEM",
                rows.leads(
                    "find-profile",
                    "Find your headphones",
                    Some("Thousands of measured ones, from AutoEq".into()),
                    None,
                    p,
                    {
                        let hub = rows.hub.clone();
                        move |window, cx| hub.open(Page::Profiles, window, cx)
                    },
                ),
            )
            .line_if(phone::HAS_MORE, "Import profile from a file Equalizer APO AutoEq", || {
                let session = rows.hub.session.clone();
                rows.leads(
                    "open-profile",
                    "From a file",
                    Some("A text file from AutoEq or for Equalizer APO".into()),
                    None,
                    p,
                    move |_, cx| session.update(cx, |session, cx| session.open_profile(cx)),
                )
                .into_any_element()
            }),
        match free {
            true => curves.line("Curves saved save delete profiles", draw_kept(rows, session, p)),
            false => {
                let own = session.own.curves.iter().find(|curve| curve.is_on(effects)).cloned();
                curves
                    .line("Presets flat bass boost cut treble vocal rock pop jazz classical electronic", draw_curves(rows, session, p))
                    .line_if(own.is_some(), "Delete this curve", || {
                        let (session, own) = (rows.hub.session.clone(), own.clone());
                        rows.leads("delete-curve", "Delete this curve", None, None, p, move |_, cx| {
                            session.update(cx, |session, cx| own.iter().for_each(|own| session.drop_curve(own, cx)))
                        })
                        .into_any_element()
                    })
            }
        },
        Card::new()
            .line(
                "Pre-amp preamp level volume",
                rows.amount("preamp", "Pre-amp", decibels(effects.preamp), PREAMP, effects.preamp, p, |session, db, cx| {
                    session.try_settings(|settings| settings.playback.effects.preamp = db, cx)
                }),
            )
            // As long as a finger moves it, nothing under it comes or goes.
            .line_if(too_loud + effects.preamp > 0.05, "Make room for this curve bass treble clipping limiter", || {
                let right = parts::icon(Lucide::ChevronRight, 20., p.on_surface_variant).into_any_element();
                let (label, what) = raised_by(effects);
                let about = format!("{what} some of the sound by {} dB, which the limiter may cut", tenth_up(too_loud));
                row(label, Some(about.into()), Some(right), p)
                    .id("make-room")
                    .active(|row| row.opacity(0.7))
                    .on_click(rows.tapped(move |session, cx| {
                        session.change_settings(|settings| settings.playback.effects.preamp = -tenth_up(too_loud), cx)
                    }))
                    .into_any_element()
            })
            .line(
                "Balance left right",
                rows.amount("balance", "Balance", side(balance), BALANCE, balance, p, |session, part, cx| {
                    session.try_settings(|settings| settings.playback.effects.balance = part / 100., cx)
                }),
            ),
    ]
}

/// Ten bars.
fn draw_ten(rows: &Rows, effects: &Effects, p: Palette) -> Div {
    let session = rows.hub.session.clone();
    let bars = bands::bands(&rows.bands, effects.eq, effects.eq_on, HIGH, p, move |band, gain, lifted, _, cx| {
        session.update(cx, |session, cx| {
            session.try_settings(
                |settings| {
                    let effects = &mut settings.playback.effects;
                    // Whoever moves a band wants to hear it.
                    effects.eq_on |= effects.eq[band] != gain;
                    effects.eq[band] = gain;
                },
                cx,
            );
            if lifted {
                session.write_settings(cx);
            }
        });
    });
    div().child(bars.pt(px(4.)).pb(px(2.)))
}

/// Bands anywhere: their curve, one after the other to pick from, and what
/// the picked one is set to.
fn draw_free(rows: &Rows, effects: &Effects, p: Palette) -> Div {
    let (bands, chosen) = (&effects.bands, rows.graph.chosen.clone());
    let session = rows.hub.session.clone();
    let curve = graph::graph(&rows.graph, bands, effects.eq_on, GRAPH, p, move |n, band, done, _, cx| {
        session.update(cx, |session, cx| session.set_band(n, band, done, cx))
    });
    let picked = chosen.get().min(bands.len().saturating_sub(1));

    // In the order of their frequencies, whatever order they are kept in.
    let mut order: Vec<usize> = (0..bands.len()).collect();
    order.sort_by(|a, b| bands[*a].hz.total_cmp(&bands[*b].hz));
    // The strip begins with an empty place.
    rows.graph.show(1 + order.iter().position(|n| *n == picked).unwrap_or(0));
    let chips = order.into_iter().map(|n| {
        let chosen = chosen.clone();
        chip(("band", n), n == picked, p)
            .on_click(move |_, window, _| {
                chosen.set(n);
                window.refresh();
            })
            .child(called(bands[n].hz))
    });
    let (session, last) = (rows.hub.session.clone(), chosen.clone());
    let add = chip("add-band", false, p)
        .text_color(p.primary)
        .on_click(move |_, _, cx| {
            if let Some(n) = session.update(cx, |session, cx| session.add_band(cx)) {
                last.set(n);
            }
        })
        .child(parts::icon(Lucide::Plus, 16., p.primary))
        .child("Band");
    let loose = |chip: Stateful<Div>| chip.flex_none().min_w(px(54.)).px(px(13.));
    let strip = h_flex()
        .id("bands")
        // As wide as the card, out to its edges.
        .mx(-CARD)
        .overflow_x_scroll()
        // Or a finger moving up the page would move the row sideways.
        .restrict_scroll_to_axis()
        .track_scroll(&rows.graph.strip)
        .child(div().flex_none().w(CARD).h(px(1.)))
        .children(chips.chain([add]).map(|chip| div().flex_none().pr(px(8.)).child(loose(chip))))
        .child(div().flex_none().w(CARD - px(8.)).h(px(1.)));

    v_flex()
        .pt(px(6.))
        .child(curve)
        .child(div().pt(px(12.)).pb(px(8.)).child(strip))
        .children(bands.get(picked).map(|band| draw_band(rows, picked, *band, p)))
        .when(bands.is_empty(), |all| all.child(spread("There are no bands. Add one, or find your headphones below.", p)))
}

fn draw_band(rows: &Rows, n: usize, band: Band, p: Palette) -> Div {
    let shapes = [("Low shelf", (n, Shape::LowShelf)), ("Peak", (n, Shape::Peak)), ("High shelf", (n, Shape::HighShelf))];
    let amount = |id, label: &'static str, said: String, scale, value, set: fn(Band, f32) -> Band| {
        let session = rows.hub.session.clone();
        slider::slider(id, label, said, &rows.grips, scale, value, p, move |value, lifted, _, cx| {
            session.update(cx, |session, cx| session.set_band(n, set(band, value), lifted, cx))
        })
    };
    let wide = match band.shape {
        Shape::Peak => amount("band-width", "Width", said_width(band.q), WIDTH, 1. - band.q.log10(), |band, wide| Band {
            q: q_of(1. - wide),
            ..band
        }),
        _ => amount("band-steepness", "Steepness", format!("Q {:.2}", band.q), WIDTH, 1. + band.q.log10(), |band, steep| Band {
            q: q_of(steep - 1.),
            ..band
        }),
    };
    let session = rows.hub.session.clone();
    v_flex()
        .child(rows.pills("band-shape", &shapes, (n, band.shape), true, p, |session, (n, shape), cx| {
            if let Some(&band) = session.settings.playback.effects.bands.get(n) {
                session.set_band(n, Band { shape, ..band }, true, cx);
            }
        }))
        .child(amount("band-hz", "Frequency", said_hz(band.hz), ALONG, part_of(band.hz), |band, part| Band {
            hz: hz_at(part),
            ..band
        }).pt(px(10.)))
        .child(amount("band-gain", "Gain", decibels(tenth(band.gain)), RAISES, band.gain, |band, gain| Band {
            gain: tenth(gain),
            ..band
        }))
        .child(wide)
        .child(
            h_flex().pt(px(6.)).gap(px(10.)).children([
                parts::pill("flat-band", Some(Lucide::RotateCcw), "Set to 0 dB", false, p).on_click({
                    let session = session.clone();
                    move |_, _, cx| session.update(cx, |session, cx| session.set_band(n, Band { gain: 0., ..band }, true, cx))
                }),
                parts::pill("drop-band", Some(Lucide::Trash), "Remove", false, p)
                    .on_click(move |_, _, cx| session.update(cx, |session, cx| session.drop_band(n, cx))),
            ]),
        )
}

/// The person's own with free bands, profiles among them, one under the
/// other: their names are long.
fn draw_kept(rows: &Rows, session: &Session, p: Palette) -> Div {
    let effects = &session.settings.playback.effects;
    let kept = session.own.curves.iter().filter(|curve| curve.is_free());
    let mut new = !effects.bands.is_empty();
    let lines: Vec<_> = kept
        .enumerate()
        .map(|(n, curve)| {
            let on = curve.is_on(effects);
            new &= !on;
            let (pick, drop) = (curve.clone(), curve.clone());
            let session = rows.hub.session.clone();
            h_flex()
                .id(("kept", n))
                .min_h(parts::TOUCH)
                .gap(px(12.))
                .active(|row| row.opacity(0.7))
                .on_click(rows.tapped(move |session, cx| session.use_curve(&pick, cx)))
                .child(div().flex_none().w(px(20.)).children(on.then(|| parts::icon(Lucide::Check, 18., p.primary))))
                .child(div().flex_1().min_w_0().truncate().when(on, |name| name.text_color(p.primary)).child(curve.name.clone()))
                .child(parts::icon_button(("drop-kept", n), Lucide::Trash, p.on_surface_variant, p).mr(px(-10.)).on_click(
                    move |_, _, cx| {
                        cx.stop_propagation();
                        session.update(cx, |session, cx| session.drop_curve(&drop, cx));
                    },
                ))
        })
        .collect();
    let none = lines.is_empty() && !new;
    v_flex()
        .children(lines)
        .when(none, |all| all.child(spread("What you save, and profiles you pick, are kept here.", p)))
        .when(new, |all| {
            let hub = rows.hub.clone();
            all.child(rows.leads("save-kept", "Save what is set now", None, None, p, move |window, cx| {
                hub.sheet(save_as(&hub.session), window, cx)
            }))
        })
}

/// The sheet that asks for a curve's name.
fn save_as(session: &Entity<Session>) -> Sheet {
    let session = session.clone();
    Sheet::Name {
        title: "Save this curve".into(),
        now: "".into(),
        button: "Save",
        on_done: Rc::new(move |name, _, cx| session.update(cx, |session, cx| session.save_curve(name.into(), cx))),
    }
}

/// The engine's curves for the ten bands and the person's own, to be set with
/// a tap.
fn draw_curves(rows: &Rows, session: &Session, p: Palette) -> Div {
    let gains = session.settings.playback.effects.eq;
    let known = EQ_PRESETS.iter().map(|&(name, gains)| (SharedString::from(name), gains));
    let own = session.own.curves.iter().filter(|curve| !curve.is_free());
    let own = own.map(|curve| (SharedString::from(curve.name.clone()), curve.gains));
    let mut new = true;
    let mut chips: Vec<AnyElement> = known
        .chain(own)
        .enumerate()
        .map(|(n, (name, to))| {
            // The first of two that are the same is the one that is on.
            let on = to == gains && std::mem::take(&mut new);
            chip(("curve", n), on, p)
                .on_click(rows.tapped(move |session, cx| {
                    session.change_settings(
                        |settings| {
                            let effects = &mut settings.playback.effects;
                            effects.eq = to;
                            // A curve is picked to be heard.
                            effects.eq_on |= to != [0.; 10];
                        },
                        cx,
                    )
                }))
                .child(div().min_w_0().truncate().child(name))
                .into_any_element()
        })
        .collect();
    if new {
        let hub = rows.hub.clone();
        chips.push(
            chip(("curve", usize::MAX), false, p)
                .text_color(p.primary)
                .on_click(move |_, window, cx| hub.sheet(save_as(&hub.session), window, cx))
                .child(parts::icon(Lucide::Plus, 16., p.primary))
                .child("Save")
                .into_any_element(),
        );
    }
    // The last row's are as wide as the others, for which the empty places
    // need the same room at their sides.
    while !chips.len().is_multiple_of(ACROSS) {
        chips.push(div().flex_1().px(CHIP_SIDE).into_any_element());
    }
    let mut lines = v_flex().gap(px(8.)).py(px(6.));
    let mut chips = chips.into_iter().peekable();
    while chips.peek().is_some() {
        lines = lines.child(div().flex().w_full().gap(px(8.)).children(chips.by_ref().take(ACROSS).collect::<Vec<_>>()));
    }
    lines
}

const CHIP_SIDE: Pixels = px(8.);

fn chip(id: impl Into<ElementId>, on: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(40.))
        .px(CHIP_SIDE)
        .gap(px(4.))
        .justify_center()
        .rounded(px(20.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .bg(if on { p.primary } else { p.surface_container_high })
        .text_color(if on { p.on_primary } else { p.on_surface })
        .active(|chip| chip.opacity(0.7))
}

/// What the bands are set to, by its name.
pub fn name_of(effects: &Effects, own: &[Curve]) -> SharedString {
    let flat = effects.bands.iter().all(|band| band.gain == 0.);
    let known = match effects.parametric {
        true => flat.then_some("Flat"),
        false => EQ_PRESETS.iter().find(|(_, gains)| *gains == effects.eq).map(|(name, _)| *name),
    };
    let own = || own.iter().find(|curve| curve.is_on(effects)).map(|curve| curve.name.clone().into());
    known.map(Into::into).or_else(own).unwrap_or_else(|| "A curve of your own".into())
}

fn tenth(db: f32) -> f32 {
    (db * 10.).round() / 10.
}

/// What there is to make room for, and how the sentence about it begins.
fn raised_by(effects: &Effects) -> (&'static str, &'static str) {
    match (effects.bass > 0. || effects.treble > 0., effects.eq_on) {
        (false, _) => ("Make room for this curve", "It raises"),
        (true, false) => ("Make room for bass and treble", "They raise"),
        (true, true) => ("Make room for bass and treble", "With the equaliser they raise"),
    }
}

/// The next tenth of a decibel that is not below it.
fn tenth_up(db: f32) -> f32 {
    (db * 10. - 0.01).ceil() / 10.
}

/// Q from its power of ten, to two digits after the point.
fn q_of(power: f32) -> f32 {
    ((10f32.powf(power) * 100.).round() / 100.).clamp(Q.0, Q.1)
}

/// "105 Hz", "3,070 Hz".
fn said_hz(hz: f32) -> String {
    format!("{} Hz", symphh_engine::words::thousands(hz.round() as usize))
}

/// How wide a peak is between the points where half its gain is left, in
/// octaves, and the same as a Q.
fn said_width(q: f32) -> String {
    let octaves = 2. * (1. / (2. * q)).asinh() / std::f32::consts::LN_2;
    let octaves = if octaves < 1. { format!("{octaves:.2}") } else { format!("{octaves:.1}") };
    format!("{octaves} octaves / Q {q:.2}")
}

/// "Centre", "30% left".
fn side(balance: f32) -> String {
    match balance {
        left if left < 0. => format!("{}% left", -left),
        right if right > 0. => format!("{right}% right"),
        _ => "Centre".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Band, Curve, EQ_PRESETS, Effects, name_of, q_of, raised_by, said_hz, said_width, side, tenth_up};

    #[test]
    fn a_curve_goes_by_its_name() {
        let ten = |gains| Effects { eq: gains, ..Default::default() };
        let free = |gain| Effects { parametric: true, bands: vec![Band::peak(1000., gain, 1.)], ..ten([2.; 10]) };
        let own = [Curve::of("Warm evening".into(), &ten([2.; 10])), Curve::of("IEM".into(), &free(3.))];
        assert_eq!(name_of(&ten([0.; 10]), &own), "Flat");
        assert_eq!(name_of(&ten(EQ_PRESETS[1].1), &own), EQ_PRESETS[1].0);
        assert_eq!(name_of(&ten([2.; 10]), &own), "Warm evening");
        assert_eq!(name_of(&ten([3.; 10]), &own), "A curve of your own");
        assert_eq!(name_of(&free(3.), &own), "IEM");
        assert_eq!(name_of(&free(0.), &own), "Flat");
        assert_eq!(name_of(&free(2.), &own), "A curve of your own");
    }

    #[test]
    fn the_balance_says_which_side() {
        assert_eq!([side(0.), side(-30.), side(100.)], ["Centre", "30% left", "100% right"]);
    }

    #[test]
    fn a_band_says_what_it_is_set_to() {
        assert_eq!([said_hz(105.), said_hz(3070.)], ["105 Hz", "3,070 Hz"]);
        assert_eq!([said_width(1.41), said_width(4.32)], ["1.0 octaves / Q 1.41", "0.33 octaves / Q 4.32"]);
        assert_eq!([q_of(0.), q_of(-1.), q_of(1.), q_of(9.)], [1., 0.1, 10., 10.]);
    }

    #[test]
    fn the_room_made_is_enough() {
        assert_eq!([tenth_up(6.), tenth_up(6.03), tenth_up(5.96)], [6., 6.1, 6.]);
    }

    #[test]
    fn room_is_made_for_whatever_raises_the_sound() {
        let set = |eq_on, bass, treble| Effects { eq_on, eq: EQ_PRESETS[1].1, bass, treble, ..Default::default() };
        assert_eq!(set(false, 0., 0.).raises(), 0., "the curve is off");
        assert!(set(false, 6., 0.).raises() > 5.5, "bass works without the equaliser");
        assert!(set(true, 6., 0.).raises() > set(true, 0., 0.).raises() + 3., "and on top of it");
        assert_eq!(raised_by(&set(true, 0., -3.)).0, "Make room for this curve");
        assert_eq!(raised_by(&set(false, 0., 3.)), ("Make room for bass and treble", "They raise"));
        assert_eq!(raised_by(&set(true, 3., 0.)).1, "With the equaliser they raise");
    }
}

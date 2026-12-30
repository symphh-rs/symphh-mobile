//! Ten bands, the curves they can be set to at once, and what goes with them.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::player::EQ_PRESETS;

use super::Card;
use super::sound::decibels;
use crate::look::bands;
use crate::look::material::Palette;
use crate::look::parts;
use crate::look::slider::Scale;
use crate::screens::Sheet;
use crate::phone;
use crate::screens::setting::{Rows, row};
use crate::session::{Curve, Session};

const PREAMP: Scale = Scale::new(-12., 12., 0.5);
const BALANCE: Scale = Scale::new(-100., 100., 5.);
/// How high the bars are.
const HIGH: f32 = 216.;
/// How many curves stand beside each other.
const ACROSS: usize = 3;

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let effects = &session.settings.playback.effects;
    let (gains, on) = (effects.eq, effects.eq_on);
    let held = rows.hub.session.clone();
    let bars = bands::bands(&rows.bands, gains, on, HIGH, p, move |band, gain, lifted, _, cx| {
        held.update(cx, |session, cx| {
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
    let own = session.own.curves.iter().position(|curve| curve.gains == gains);
    let balance = (effects.balance * 100.).round();
    vec![
        Card::new()
            .line(
                "Equaliser on off",
                rows.switch("eq-on", "Equaliser", None, on, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.effects.eq_on = on, cx)
                }),
            )
            .line_if(phone::CAN_METER, "Remember for these headphones each per device", || {
                let about = SharedString::from(session.ears());
                let state = parts::toggle(session.own.per_ears, p).into_any_element();
                let on = !session.own.per_ears;
                row("One for each pair of headphones", Some(about), Some(state), p)
                    .id("per-ears")
                    .active(|row| row.opacity(0.7))
                    .on_click(rows.tapped(move |session, cx| session.tune_each(on, cx)))
                    .into_any_element()
            })
            .line("Equaliser bands bass treble hertz", bars.pt(px(4.)).pb(px(2.))),
        Card::named("Curves")
            .line("Presets flat bass boost cut treble vocal rock pop jazz classical electronic", draw_curves(rows, session, p))
            .line_if(own.is_some(), "Delete this curve", || {
                rows.leads("delete-curve", "Delete this curve", None, None, p, {
                    let session = rows.hub.session.clone();
                    move |_, cx| {
                        session.update(cx, |session, cx| {
                            session.change_own(|own| own.curves.retain(|curve| curve.gains != gains), cx);
                        })
                    }
                })
                .into_any_element()
            }),
        Card::new()
            .line(
                "Pre-amp preamp level volume",
                rows.amount("preamp", "Pre-amp", decibels(effects.preamp), PREAMP, effects.preamp, p, |session, db, cx| {
                    session.try_settings(|settings| settings.playback.effects.preamp = db, cx)
                }),
            )
            .line(
                "Balance left right",
                rows.amount("balance", "Balance", side(balance), BALANCE, balance, p, |session, part, cx| {
                    session.try_settings(|settings| settings.playback.effects.balance = part / 100., cx)
                }),
            ),
    ]
}

/// The engine's curves and the person's own, to be set with a tap.
fn draw_curves(rows: &Rows, session: &Session, p: Palette) -> Div {
    let gains = session.settings.playback.effects.eq;
    let known = EQ_PRESETS.iter().map(|&(name, gains)| (SharedString::from(name), gains));
    let own = session.own.curves.iter().map(|curve| (SharedString::from(curve.name.clone()), curve.gains));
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
                .on_click(move |_, window, cx| {
                    let session = hub.session.clone();
                    let name = Sheet::Name {
                        title: "Save this curve".into(),
                        button: "Save",
                        on_done: Rc::new(move |name, _, cx| {
                            session.update(cx, |session, cx| {
                                session.change_own(|own| own.curves.push(Curve { name: name.into(), gains }), cx)
                            })
                        }),
                    };
                    hub.sheet(name, window, cx);
                })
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
pub fn name_of(gains: &[f32; 10], own: &[Curve]) -> SharedString {
    let known = EQ_PRESETS.iter().find(|(_, known)| known == gains).map(|(name, _)| (*name).into());
    let own = || own.iter().find(|curve| curve.gains == *gains).map(|curve| curve.name.clone().into());
    known.or_else(own).unwrap_or_else(|| "A curve of your own".into())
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
    use super::{Curve, EQ_PRESETS, name_of, side};

    #[test]
    fn a_curve_goes_by_its_name() {
        let own = [Curve { name: "Warm evening".into(), gains: [2.; 10] }];
        assert_eq!(name_of(&[0.; 10], &own), "Flat");
        assert_eq!(name_of(&EQ_PRESETS[1].1, &own), EQ_PRESETS[1].0);
        assert_eq!(name_of(&[2.; 10], &own), "Warm evening");
        assert_eq!(name_of(&[3.; 10], &own), "A curve of your own");
    }

    #[test]
    fn the_balance_says_which_side() {
        assert_eq!([side(0.), side(-30.), side(100.)], ["Centre", "30% left", "100% right"]);
    }
}

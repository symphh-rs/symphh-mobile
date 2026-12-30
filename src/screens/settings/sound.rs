//! Between the songs, how loud they are, and how fast. The equaliser has a
//! page of its own.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use symphh_engine::config::Levelling;
use symphh_engine::resample::Quality;

use super::{Card, Group, equaliser};
use crate::look::material::Palette;
use crate::look::slider::Scale;
use crate::screens::Page;
use crate::screens::setting::{Rows, spread};
use crate::session::Session;

const CROSSFADE: Scale = Scale::new(0., 12., 0.5);
const LEVEL: Scale = Scale::new(-12., 12., 0.5);
const SPEED: Scale = Scale::new(0.5, 2., 0.05);

const LEVELLING: [(&str, Levelling); 3] =
    [("Off", Levelling::Off), ("By song", Levelling::Track), ("By album", Levelling::Album)];
const QUALITY: [(&str, Quality); 3] = [("Fast", Quality::Fast), ("High", Quality::High), ("Best", Quality::Best)];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let playback = &session.settings.playback;
    let effects = &playback.effects;
    let hub = rows.hub.clone();
    let on = if effects.eq_on { "On" } else { "Off" };
    let curve = equaliser::name_of(&effects.eq, &session.own.curves);

    let blends = playback.crossfade > 0.;
    let levels = playback.levelling != Levelling::Off;
    vec![
        Card::new().line(
            "Equaliser bass treble bands",
            rows.leads("equaliser", "Equaliser", Some(curve), Some(on.into()), p, move |window, cx| {
                hub.open(Page::Setting(Group::Equaliser), window, cx)
            }),
        ),
        Card::named("Between songs")
            .line(
                "Crossfade blend overlap",
                rows.amount("crossfade", "Crossfade", seconds(playback.crossfade), CROSSFADE, playback.crossfade, p, |session, secs, cx| {
                    session.try_settings(|settings| settings.playback.crossfade = secs, cx)
                }),
            )
            .line_if(blends, "Also when you skip crossfade", || {
                rows.switch("crossfade-skip", "Also when you skip", None, playback.crossfade_on_skip, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.crossfade_on_skip = on, cx)
                })
                .into_any_element()
            })
            // With a crossfade there is no gap to be had.
            .line_if(!blends, "Gapless pause break between songs", || {
                rows.switch("gapless", "Gapless", Some("Albums play on without a break"), playback.gapless, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.gapless = on, cx)
                })
                .into_any_element()
            })
            .line(
                "Fade when pausing resume",
                rows.switch("fade-pause", "Fade when pausing", None, playback.fade_on_pause, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.fade_on_pause = on, cx)
                }),
            ),
        Card::named("Volume levelling")
            .line(
                "ReplayGain loudness normalise volume same",
                v_flex()
                    .pt(gpui_kit::px(2.))
                    .pb(gpui_kit::px(6.))
                    .child(rows.pills("levelling", &LEVELLING, playback.levelling, true, p, |session, levelling, cx| {
                        session.change_settings(|settings| settings.playback.levelling = levelling, cx)
                    }))
                    .child(spread("Plays quiet and loud songs equally loud", p)),
            )
            .line_if(levels, "Songs with ReplayGain", || {
                let db = playback.levelling_preamp;
                rows.amount("levelled", "Songs with ReplayGain", decibels(db), LEVEL, db, p, |session, db, cx| {
                    session.try_settings(|settings| settings.playback.levelling_preamp = db, cx)
                })
                .into_any_element()
            })
            .line_if(levels, "Songs without ReplayGain", || {
                let db = playback.unlevelled_gain;
                rows.amount("unlevelled", "Songs without", decibels(db), LEVEL, db, p, |session, db, cx| {
                    session.try_settings(|settings| settings.playback.unlevelled_gain = db, cx)
                })
                .into_any_element()
            }),
        Card::named("Playing")
            .line(
                "Speed tempo faster slower",
                rows.amount("speed", "Speed", times(playback.speed), SPEED, playback.speed, p, |session, speed, cx| {
                    session.try_settings(|settings| settings.playback.speed = speed, cx)
                }),
            )
            .line(
                "Mono one ear both",
                rows.switch("mono", "Mono", Some("Both ears hear everything"), effects.mono, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.effects.mono = on, cx)
                }),
            )
            .line(
                "Resampling quality conversion sample rate",
                rows.pill_row("resampling", "Resampling", &QUALITY, effects.resampling.quality, p, |session, quality, cx| {
                    session.change_settings(|settings| settings.playback.effects.resampling.quality = quality, cx)
                }),
            ),
    ]
}

/// "4 s", "0.5 s", "Off".
fn seconds(secs: f32) -> String {
    if secs == 0. { "Off".into() } else { format!("{secs} s") }
}

/// "+2 dB", "−3.5 dB", "0 dB", with a sign as wide as the plus.
pub fn decibels(db: f32) -> String {
    match db {
        up if up > 0. => format!("+{up} dB"),
        down if down < 0. => format!("−{} dB", -down),
        _ => "0 dB".into(),
    }
}

/// "1.0×", "1.25×".
fn times(speed: f32) -> String {
    let hundredths = (speed * 100.).round() as u32;
    if hundredths.is_multiple_of(10) { format!("{:.1}×", speed) } else { format!("{:.2}×", speed) }
}

#[cfg(test)]
mod tests {
    use super::{SPEED, decibels, seconds, times};

    #[test]
    fn amounts_are_said_shortly() {
        assert_eq!([seconds(0.), seconds(4.), seconds(0.5)], ["Off", "4 s", "0.5 s"]);
        assert_eq!([decibels(2.), decibels(-3.5), decibels(0.), decibels(-0.)], ["+2 dB", "−3.5 dB", "0 dB", "0 dB"]);
        assert_eq!([times(1.), times(1.25), times(0.5)], ["1.0×", "1.25×", "0.5×"]);
    }

    #[test]
    fn the_usual_speed_can_be_set_again() {
        assert_eq!(times(SPEED.value(SPEED.part(1.))), "1.0×");
        assert!((SPEED.value(SPEED.part(1.)) - 1.).abs() < 1e-4);
    }
}

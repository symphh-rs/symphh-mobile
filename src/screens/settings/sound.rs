//! How loud songs are and how fast, and the way to all else that is done to
//! the sound.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::channels::Crossfeed;
use symphh_engine::config::Levelling;
use symphh_engine::player::WIDEST;
use symphh_engine::resample::Quality;
use symphh_engine::stretch::KEY_MOST;
use symphh_engine::words;

use super::{Card, Group, equaliser};
use crate::look::material::Palette;
use crate::look::slider::Scale;
use crate::screens::{Page, Sheet};
use crate::screens::setting::{Rows, spread};
use crate::session::Session;

const VOLUME: Scale = Scale::new(0., 100., 1.);
const LEVEL: Scale = Scale::new(-12., 12., 0.5);
const SPEED: Scale = Scale::new(0.5, 2., 0.05);
const KEY: Scale = Scale::new(-KEY_MOST, KEY_MOST, 0.5);
/// In percent, whose steps are whole: at 100 the songs are to stay as they are.
const WIDTH: Scale = Scale::new(0., WIDEST * 100., 5.);

const LEVELLING: [(&str, Levelling); 3] =
    [("Off", Levelling::Off), ("By song", Levelling::Track), ("By album", Levelling::Album)];

const CROSSFEED: [(&str, Crossfeed); 4] =
    [("Off", Crossfeed::Off), ("Light", Crossfeed::Light), ("Medium", Crossfeed::Medium), ("Strong", Crossfeed::Strong)];

pub fn draw_volume(rows: &Rows, session: &Session, p: Palette) -> Div {
    let volume = session.own.volume;
    rows.amount("volume", "Volume in sympHH", format!("{volume}%"), VOLUME, volume as f32, p, |session, percent, cx| {
        session.set_volume(percent as u32, cx)
    })
}

pub fn draw_bass(rows: &Rows, session: &Session, p: Palette) -> Div {
    let db = session.settings.playback.effects.bass;
    rows.amount("bass", "Bass", decibels(db), LEVEL, db, p, |session, db, cx| {
        session.try_settings(|settings| settings.playback.effects.bass = db, cx)
    })
}

pub fn draw_treble(rows: &Rows, session: &Session, p: Palette) -> Div {
    let db = session.settings.playback.effects.treble;
    rows.amount("treble", "Treble", decibels(db), LEVEL, db, p, |session, db, cx| {
        session.try_settings(|settings| settings.playback.effects.treble = db, cx)
    })
}

pub fn draw_speed(rows: &Rows, session: &Session, p: Palette) -> Div {
    let speed = session.settings.playback.speed;
    rows.amount("speed", "Speed", times(speed), SPEED, speed, p, |session, speed, cx| {
        session.try_settings(|settings| settings.playback.speed = speed, cx)
    })
}

pub fn draw_pitch(rows: &Rows, session: &Session, p: Palette) -> Stateful<Div> {
    let about = "Voices stay as high as they are at any speed";
    rows.switch("keep-pitch", "Keep the pitch", Some(about), session.settings.playback.keep_pitch, p, |session, on, cx| {
        session.change_settings(|settings| settings.playback.keep_pitch = on, cx)
    })
}

/// Without a word about it where there is no need, as in the player's sheet.
pub fn draw_key(rows: &Rows, session: &Session, p: Palette) -> Div {
    let key = session.settings.playback.semitones;
    rows.amount_to_usual("key", ("Key", words::semitones(key).into()), KEY, (key, 0.), p, |session, key, cx| {
        session.try_settings(|settings| settings.playback.semitones = key, cx)
    })
    .children((!session.can_change_key()).then(|| spread("Songs stay in their own key on the output that is in use", p).pt_0()))
}

fn draw_width(rows: &Rows, width: f32, p: Palette) -> Div {
    let percent = (width * 100.).round();
    rows.amount("width", "Stereo width", format!("{percent}%"), WIDTH, percent, p, |session, percent, cx| {
        session.try_settings(|settings| settings.playback.effects.width = percent / 100., cx)
    })
}

fn draw_crossfeed(rows: &Rows, crossfeed: Crossfeed, p: Palette) -> Div {
    v_flex()
        .py(px(4.))
        .gap(px(8.))
        .child("Crossfeed")
        .child(rows.pills("crossfeed", &CROSSFEED, crossfeed, true, p, |session, crossfeed, cx| {
            session.change_settings(|settings| settings.playback.effects.crossfeed = crossfeed, cx)
        }))
        .child(spread("Lets each ear hear a little of the other side, as from loudspeakers. For headphones.", p).pt_0())
}

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let playback = &session.settings.playback;
    let effects = &playback.effects;
    let opens = |group: Group| {
        let hub = rows.hub.clone();
        move |window: &mut Window, cx: &mut App| hub.open(Page::Setting(group), window, cx)
    };
    let hub = rows.hub.clone();
    let on = if effects.eq_on { "On" } else { "Off" };
    let curve = equaliser::name_of(effects, &session.own.curves);
    let between = match (playback.crossfade > 0., playback.gapless) {
        (true, _) => format!("{} s", playback.crossfade),
        (false, true) => "Gapless".into(),
        (false, false) => "Off".into(),
    };
    let quality = match effects.resampling.quality {
        Quality::Fast => "Fast",
        Quality::High => "High",
        Quality::Best => "Best",
    };

    let levels = playback.levelling != Levelling::Off;
    vec![
        Card::new()
            .line(
                "Equaliser bass treble bands",
                rows.leads("equaliser", "Equaliser", Some(curve), Some(on.into()), p, opens(Group::Equaliser)),
            )
            .line(
                "Crossfade and fades gapless pause",
                rows.leads(
                    "fades",
                    "Crossfade and fades",
                    Some("From song to song, and when pausing".into()),
                    Some(between.into()),
                    p,
                    opens(Group::Fades),
                ),
            )
            .line(
                "Resampling and surround quality sample rate",
                rows.leads(
                    "resampler",
                    "Resampling and surround",
                    Some("Other sample rates, and more than two channels".into()),
                    Some(quality.into()),
                    p,
                    opens(Group::Resampling),
                ),
            )
            .line(
                "Sound path audio info output bit depth",
                rows.leads(
                    "sound-path",
                    "Sound path",
                    Some("What the song goes through, step by step".into()),
                    None,
                    p,
                    move |window, cx| hub.sheet(Sheet::Path, window, cx),
                ),
            ),
        Card::named("Playing")
            .line("Volume in sympHH app level fine", draw_volume(rows, session, p))
            .line("Bass low tone deep", draw_bass(rows, session, p))
            .line("Treble high tone bright", draw_treble(rows, session, p))
            .line("Speed tempo faster slower", draw_speed(rows, session, p))
            .line(
                "Key semitones pitch transpose higher lower sing karaoke",
                draw_key(rows, session, p).when(session.can_change_key(), |row| {
                    row.child(spread("Higher or lower at the same speed. Anything but normal is a little quieter, by 3 dB.", p).pt_0())
                }),
            )
            .line("Keep the pitch speed tempo key nightcore slowed", draw_pitch(rows, session, p))
            .line(
                "Mono one ear both",
                rows.switch("mono", "Mono", Some("Both ears hear everything"), effects.mono, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.effects.mono = on, cx)
                }),
            )
            // Of two sides that are the same there is no width.
            .line_if(!effects.mono, "Stereo width wide wider narrow", || draw_width(rows, effects.width, p).into_any_element())
            // Nor is there another side to hear.
            .line_if(!effects.mono && effects.width > 0., "Crossfeed headphones other side ear loudspeakers", || {
                draw_crossfeed(rows, effects.crossfeed, p).into_any_element()
            }),
        Card::named("Volume levelling")
            .line(
                "ReplayGain loudness normalise volume same",
                v_flex()
                    .pt(px(2.))
                    .pb(px(6.))
                    .child(rows.pills("levelling", &LEVELLING, playback.levelling, true, p, |session, levelling, cx| {
                        session.change_settings(|settings| settings.playback.levelling = levelling, cx)
                    }))
                    .child(spread("Plays quiet and loud songs equally loud", p)),
            )
            .line_if(playback.levelling == Levelling::Album, "Albums only when played in order ReplayGain shuffle mixed", || {
                rows.switch(
                    "album-in-order",
                    "Albums only when played in order",
                    Some("Other songs by themselves"),
                    playback.album_in_order_only,
                    p,
                    |session, on, cx| session.change_settings(|settings| settings.playback.album_in_order_only = on, cx),
                )
                .into_any_element()
            })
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
    ]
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
    use symphh_engine::player::EQ_RANGE;

    use symphh_engine::words::semitones;

    use super::{KEY, LEVEL, SPEED, WIDTH, decibels, times};

    #[test]
    fn amounts_are_said_shortly() {
        assert_eq!([decibels(2.), decibels(-3.5), decibels(0.), decibels(-0.)], ["+2 dB", "−3.5 dB", "0 dB", "0 dB"]);
        assert_eq!([times(1.), times(1.25), times(0.5)], ["1.0×", "1.25×", "0.5×"]);
    }

    #[test]
    fn the_usual_speed_can_be_set_again() {
        assert_eq!(times(SPEED.value(SPEED.part(1.))), "1.0×");
        assert!((SPEED.value(SPEED.part(1.)) - 1.).abs() < 1e-4);
    }

    #[test]
    fn a_key_goes_half_an_octave_either_way() {
        assert_eq!([0., 1.].map(|part| semitones(KEY.value(part))), ["−6 semitones", "+6 semitones"]);
        assert_eq!(semitones(KEY.value(KEY.part(-2.5))), "−2.5 semitones");
        // At 0 nothing is done to the songs, and a finger finds it.
        let nearest = (0..=340).filter(|x| KEY.value(*x as f32 / 340.) == 0.);
        assert!(nearest.count() > 10);
    }

    /// Bass and treble run through a filter at anything but 0.
    #[test]
    fn the_middle_of_a_level_is_nothing_at_all() {
        assert_eq!(LEVEL.value(LEVEL.part(0.)), 0.);
        assert_eq!([0., 1.].map(|part| LEVEL.value(part)), [-EQ_RANGE, EQ_RANGE], "as far as the engine goes");
    }

    /// Anything but 1.0 would have the engine work on every sample.
    #[test]
    fn a_hundred_percent_leaves_the_songs_as_they_are() {
        assert_eq!(WIDTH.value(WIDTH.part(100.)) / 100., 1.);
        let bar = 378.;
        let nearest = (0..=378).filter(|x| WIDTH.value(*x as f32 / bar) / 100. == 1.);
        assert!(nearest.count() > 5, "a finger near the middle sets it too");
        assert_eq!([0., 1.].map(|part| WIDTH.value(part) / 100.), [0., 2.]);
    }
}

//! Songs brought to the phone's own rate, and those with more than two
//! channels to two.

use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::channels::MixLevel;
use symphh_engine::resample::Quality;

use super::Card;
use crate::look::material::Palette;
use crate::screens::setting::{Rows, spread};
use crate::session::Session;

const QUALITY: [(&str, Quality); 3] = [("Fast", Quality::Fast), ("High", Quality::High), ("Best", Quality::Best)];
const LEVELS: [(&str, MixLevel); 3] =
    [("Safe", MixLevel::Safe), ("Louder", MixLevel::Louder), ("Loudest", MixLevel::Loudest)];
/// In percent. Each new one has the player work out another filter, so there
/// are a few to pick from and no bar.
const CUTOFFS: [u32; 6] = [80, 85, 90, 95, 97, 99];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let effects = &session.settings.playback.effects;
    let mut cutoffs = vec![(SharedString::from("Automatic"), None)];
    cutoffs.extend(CUTOFFS.map(|percent| (SharedString::from(format!("{percent}%")), Some(percent))));
    let cutoff = effects.resampling.cutoff.map(|cutoff| (cutoff * 100.).round() as u32);
    // One that was set on a computer may be another.
    if !cutoffs.iter().any(|(_, known)| *known == cutoff) {
        cutoffs.push((format!("{}%", cutoff.unwrap_or_default()).into(), cutoff));
    }
    vec![
        Card::named("Resampling")
            .line(
                "Quality conversion sample rate resampler",
                div()
                    .pt(px(2.))
                    .pb(px(6.))
                    .child(rows.pills("resampling", &QUALITY, effects.resampling.quality, true, p, |session, quality, cx| {
                        session.change_settings(|settings| settings.playback.effects.resampling.quality = quality, cx)
                    }))
                    .child(spread(
                        "For songs at another rate than the phone plays. Best takes the most battery.",
                        p,
                    )),
            )
            .line(
                "Cutoff filter lowpass bandwidth treble",
                rows.pick("cutoff", "Cutoff", cutoffs, &cutoff, p, |session, percent, cx| {
                    let cutoff = percent.map(|percent| percent as f32 / 100.);
                    session.change_settings(|settings| settings.playback.effects.resampling.cutoff = cutoff, cx)
                }),
            ),
        Card::named("Surround songs")
            .line(
                "Mix level 5.1 7.1 channels downmix stereo",
                div()
                    .pt(px(2.))
                    .pb(px(6.))
                    .child(rows.pills("mix-level", &LEVELS, effects.surround.level, true, p, |session, level, cx| {
                        session.change_settings(|settings| settings.playback.effects.surround.level = level, cx)
                    }))
                    .child(spread("How loud more than two channels are mixed to stereo. Safe never clips.", p)),
            )
            .line(
                "Subwoofer channel LFE bass 5.1",
                rows.switch("lfe", "Subwoofer channel", Some("Mixed in too"), effects.surround.lfe, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.effects.surround.lfe = on, cx)
                }),
            ),
    ]
}

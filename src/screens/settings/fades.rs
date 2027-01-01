//! From one song to the next, and in and out of silence.

use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::player::LONGEST_CUT;

use super::Card;
use crate::look::material::Palette;
use crate::look::slider::Scale;
use crate::screens::setting::{Rows, spread};
use crate::session::Session;

const CROSSFADE: Scale = Scale::new(0., 12., 0.5);
const FADE: Scale = Scale::new(0.05, 1., 0.05);

pub fn draw_crossfade(rows: &Rows, session: &Session, p: Palette) -> Div {
    let crossfade = session.settings.playback.crossfade;
    rows.amount("crossfade", "Crossfade", seconds(crossfade), CROSSFADE, crossfade, p, |session, secs, cx| {
        session.try_settings(|settings| settings.playback.crossfade = secs, cx)
    })
}

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let (playback, own) = (&session.settings.playback, &session.own);
    let blends = playback.crossfade > 0.;
    let cuts = own.fade_seek || own.fade_skip;
    vec![
        Card::named("Between songs")
            .line("Crossfade blend overlap", draw_crossfade(rows, session, p))
            .line_if(blends, "Also when you skip crossfade", || {
                rows.switch("crossfade-skip", "Also when you skip", None, playback.crossfade_on_skip, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.crossfade_on_skip = on, cx)
                })
                .into_any_element()
            })
            .line_if(blends, "Keep albums whole crossfade gapless", || {
                rows.switch(
                    "albums-whole",
                    "Keep albums whole",
                    Some("Songs that follow each other on an album are joined and not blended"),
                    own.albums_whole,
                    p,
                    |session, on, cx| session.change_own(|own| own.albums_whole = on, cx),
                )
                .into_any_element()
            })
            // With a crossfade there is no gap to be had.
            .line_if(!blends, "Gapless pause break between songs", || {
                rows.switch("gapless", "Gapless", Some("Albums play on without a break"), playback.gapless, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.gapless = on, cx)
                })
                .into_any_element()
            }),
        Card::named("Fades")
            .line(
                "Fade when pausing resume",
                rows.switch("fade-pause", "When pausing and going on", None, playback.fade_on_pause, p, |session, on, cx| {
                    session.change_settings(|settings| settings.playback.fade_on_pause = on, cx)
                }),
            )
            .line(
                "Fade when seeking jump",
                rows.switch("fade-seek", "When jumping within a song", None, own.fade_seek, p, |session, on, cx| {
                    session.change_own(|own| own.fade_seek = on, cx)
                }),
            )
            .line(
                "Fade when skipping to another song next previous click",
                rows.switch("fade-skip", "When skipping to another song", None, own.fade_skip, p, |session, on, cx| {
                    session.change_own(|own| own.fade_skip = on, cx)
                }),
            )
            .line_if(playback.fade_on_pause || cuts, "Fade length", || {
                let length = rows.amount("fade-length", "Length", thousandths(own.fade_secs), FADE, own.fade_secs, p, |session, secs, cx| {
                    session.try_own(|own| own.fade_secs = secs, cx)
                });
                // The player makes those no longer: a button is to answer.
                let shorter = cuts && own.fade_secs > LONGEST_CUT;
                length.children(shorter.then(|| spread("Jumps and skips take half a second at most", p))).into_any_element()
            }),
    ]
}

/// "4 s", "0.5 s", "Off".
fn seconds(secs: f32) -> String {
    if secs == 0. { "Off".into() } else { format!("{secs} s") }
}

/// "150 ms", "1000 ms".
fn thousandths(secs: f32) -> String {
    format!("{:.0} ms", secs * 1000.)
}

#[cfg(test)]
mod tests {
    use super::{FADE, seconds, thousandths};

    #[test]
    fn lengths_are_said_shortly() {
        assert_eq!([seconds(0.), seconds(4.), seconds(0.5)], ["Off", "4 s", "0.5 s"]);
        assert_eq!(thousandths(FADE.value(FADE.part(0.15))), "150 ms", "the usual one can be set again");
    }
}

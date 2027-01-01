//! How lyrics look, how Japanese is read, and where they come from.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::LyricsSize;

use super::Card;
use crate::look::material::Palette;
use crate::look::slider::Scale;
use crate::phone;
use crate::screens::Sheet;
use crate::screens::setting::{Rows, spread};
use crate::screens::sheets::{self, Held};
use crate::session::Session;

const SIZES: [(&str, LyricsSize); 4] = [
    ("Small", LyricsSize::Small),
    ("Medium", LyricsSize::Medium),
    ("Large", LyricsSize::Large),
    ("Huge", LyricsSize::Huge),
];
/// In seconds: for all songs, and what Bluetooth adds, which is never early.
const DELAY: Scale = Scale::new(-2., 2., 0.05);
const LATER: Scale = Scale::new(0., 1., 0.05);
/// In seconds.
const HOLDS: [(&str, u32); 4] = [("2 s", 2), ("4 s", 4), ("8 s", 8), ("15 s", 15)];
const STAND: [(&str, bool); 2] = [("Left", false), ("Middle", true)];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let (settings, own) = (&session.settings, &session.own);
    let hub = rows.hub.clone();
    let (said, coming, wrong) = dictionary_line(session);
    vec![
        Card::named("On the page")
            .line(
                "Size of lyrics letters text larger smaller",
                div().pt(px(4.)).pb(px(4.)).child(rows.pills("lyrics-size", &SIZES, settings.lyrics_size, true, p, |session, size, cx| {
                    session.change_settings(|settings| settings.lyrics_size = size, cx)
                })),
            )
            .line(
                "Stand left middle centre align",
                rows.pill_row("lyrics-stand", "Lines stand", &STAND, own.lyrics_middle, p, |session, middle, cx| {
                    session.change_own(|own| own.lyrics_middle = middle, cx)
                }),
            )
            .line(
                "Fade at the edges",
                rows.switch("lyrics-fade", "Fade at the edges", None, settings.lyrics_fade, p, |session, on, cx| {
                    session.change_settings(|settings| settings.lyrics_fade = on, cx)
                }),
            )
            .line(
                "Tap a line to go there seek",
                rows.switch("lyrics-tap", "Tap a line to go there", None, own.lyrics_tap, p, |session, on, cx| {
                    session.change_own(|own| own.lyrics_tap = on, cx)
                }),
            )
            .line(
                "Roll untimed lyrics scroll by itself automatic",
                rows.switch(
                    "lyrics-roll",
                    "Roll untimed lyrics",
                    Some("Moves through the text in the song's time. It cannot know where the singer is."),
                    own.lyrics_roll,
                    p,
                    |session, on, cx| session.change_own(|own| own.lyrics_roll = on, cx),
                ),
            )
            .line(
                "Scrolled by hand stays follows again after hold seconds",
                v_flex().py(px(4.)).gap(px(8.)).child("Follow again after you scroll").child(rows.pills(
                    "lyrics-hold",
                    &HOLDS,
                    own.lyrics_hold,
                    true,
                    p,
                    |session, secs, cx| session.change_own(|own| own.lyrics_hold = secs, cx),
                )),
            )
            .line(
                "Keep the screen on awake",
                rows.switch("lyrics-awake", "Keep the screen on", None, own.lyrics_awake, p, |session, on, cx| {
                    session.change_own(|own| own.lyrics_awake = on, cx)
                }),
            ),
        Card::named("Timing")
            .line(
                "Delay of all songs later earlier sync offset",
                rows.amount("lyrics-all", "All songs", delayed(own.lyrics_delay), DELAY, own.lyrics_delay, p, |session, secs, cx| {
                    session.try_own(|own| own.lyrics_delay = secs, cx)
                }),
            )
            .line_if(phone::HAS_MORE, "Delay by Bluetooth more later sync offset", || {
                let more = own.lyrics_delay_bluetooth;
                rows.amount("lyrics-bluetooth", "More by Bluetooth", delayed(more), LATER, more, p, |session, secs, cx| {
                    session.try_own(|own| own.lyrics_delay_bluetooth = secs, cx)
                })
                .into_any_element()
            })
            .line(
                "One song timing clock from source own online machine",
                spread(
                    "One song's lyrics are moved in the player, with the clock over them. Where they come from is chosen there too.",
                    p,
                )
                .pb(px(4.)),
            ),
        Card::named("Japanese, Chinese, Korean")
            .line(
                "Furigana kanji hiragana",
                rows.switch("furigana", "Furigana", None, settings.furigana, p, |session, on, cx| {
                    session.change_settings(|settings| settings.furigana = on, cx);
                }),
            )
            .line(
                "Latin reading romaji romanise pinyin",
                rows.switch("latin", "Latin reading", None, settings.romanize_lyrics, p, |session, on, cx| {
                    session.change_settings(|settings| settings.romanize_lyrics = on, cx);
                }),
            )
            .line(
                "Japanese dictionary kanji Sudachi UniDic IPADIC",
                div()
                    .child(rows.leads(
                        "dictionary",
                        "Japanese dictionary",
                        Some(said.into()),
                        None,
                        if wrong { alarmed(p) } else { p },
                        move |window, cx| hub.sheet(Sheet::Dictionary, window, cx),
                    ))
                    .children(coming.map(|part| sheets::progress(part, p).my(px(4.)))),
            ),
        Card::named("Online")
            .line("Look for missing lyrics covers fetch online LRCLIB", super::library::draw_fetch(rows, session, p))
            .line(
                "Translate by itself English automatic",
                rows.switch(
                    "lyrics-translate",
                    "Translate by itself",
                    Some("Lyrics that are not in English"),
                    own.lyrics_translate,
                    p,
                    |session, on, cx| {
                        session.change_own(|own| own.lyrics_translate = on, cx);
                        // Of the song that is on too.
                        session.translate_by_itself(cx);
                    },
                ),
            ),
    ]
}

/// "0.25 s later", "0.1 s earlier", "On time".
fn delayed(secs: f32) -> String {
    let hundredths = (secs * 100.).round();
    match hundredths {
        late if late > 0. => format!("{} s later", late / 100.),
        early if early < 0. => format!("{} s earlier", -early / 100.),
        _ => "On time".into(),
    }
}

/// The colours with the quiet one turned into that of an error.
fn alarmed(p: Palette) -> Palette {
    Palette { on_surface_variant: p.error, ..p }
}

/// The dictionary in use in a line, how much of it is here while it is on its
/// way, and whether that went wrong.
fn dictionary_line(session: &Session) -> (String, Option<f32>, bool) {
    let Some(dictionary) = session.settings.japanese_dictionary else { return ("None".into(), None, false) };
    let name = sheets::called(dictionary);
    match sheets::held(session, dictionary) {
        Held::Here => (format!("{name} / {} MB", dictionary.pin().on_disk_mb), None, false),
        Held::Coming(part) => (format!("Getting {name}, {:.0}%", part * 100.), Some(part), false),
        Held::Failed(_) | Held::No => (format!("{name} could not be fetched"), None, true),
    }
}

#[cfg(test)]
mod tests {
    use super::{DELAY, delayed};

    #[test]
    fn a_delay_says_which_way() {
        assert_eq!([delayed(0.25), delayed(-0.1), delayed(0.), delayed(-0.001)], ["0.25 s later", "0.1 s earlier", "On time", "On time"]);
        assert_eq!(delayed(DELAY.value(DELAY.part(0.))), "On time", "it can be put back");
    }
}

//! What the buttons do, what comes when the queue is over, and how the music
//! gets on with calls and other apps.

use super::Card;
use crate::look::material::Palette;
use crate::phone;
use crate::screens::setting::Rows;
use crate::session::{Notices, Session, Twice};
use gpui_kit::prelude::*;

const QUEUED: [(&str, usize); 5] = [("20", 20), ("40", 40), ("60", 60), ("80", 80), ("100", 100)];
const JUMPS: [(&str, u32); 4] = [("5 s", 5), ("10 s", 10), ("15 s", 15), ("30 s", 30)];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let (own, more) = (&session.own, phone::HAS_MORE);
    let notices = vec![
        ("Turn the music down".into(), Notices::Quieter),
        ("Pause the music".into(), Notices::Pause),
        ("Change nothing".into(), Notices::Nothing),
    ];
    let jumps = own.cover_twice == Twice::Jump;
    vec![
        Card::named("Buttons")
            .line(
                "Previous starts the song again back restart",
                rows.switch(
                    "previous-restarts",
                    "Previous starts the song again",
                    Some("Once it has played for a few seconds"),
                    own.previous_restarts,
                    p,
                    |session, on, cx| session.change_own(|own| own.previous_restarts = on, cx),
                ),
            )
            .line(
                "Double tap the cover to jump seek forward back",
                rows.switch(
                    "cover-jumps",
                    "Double tap the cover to jump",
                    Some("Left half back, right half ahead"),
                    jumps,
                    p,
                    |session, on, cx| session.change_own(|own| own.cover_twice = if on { Twice::Jump } else { Twice::Like }, cx),
                ),
            )
            .line_if(jumps, "Jump by seconds", || {
                rows.pill_row("jump-secs", "Jump by", &JUMPS, own.jump_secs, p, |session, secs, cx| {
                    session.change_own(|own| own.jump_secs = secs, cx)
                })
                .into_any_element()
            }),
        Card::named("Queue")
            .line(
                "Songs shown at first queue length show more limit",
                rows.pill_row("queue-shows", "Songs shown", &QUEUED, own.queue_shows, p, |session, songs, cx| {
                    session.change_own(|own| own.queue_shows = songs, cx)
                }),
            )
            .line(
                "Shuffle plays every song once random repeat twice",
                rows.switch(
                    "shuffle-once",
                    "Shuffle plays every song once",
                    Some("No song comes again before all others were on"),
                    own.shuffle_once,
                    p,
                    |session, on, cx| session.shuffle_once(on, cx),
                ),
            )
            .line(
                "Go on when the queue ends autoplay endless random similar",
                rows.switch(
                    "goes-on",
                    "Go on when the queue ends",
                    Some("With other songs from your library"),
                    own.goes_on,
                    p,
                    |session, on, cx| session.change_own(|own| own.goes_on = on, cx),
                ),
            )
            .line(
                "Play when sympHH opens start autoplay",
                rows.switch("plays-on-start", "Play when sympHH starts", None, own.plays_on_start, p, |session, on, cx| {
                    session.change_own(|own| own.plays_on_start = on, cx)
                }),
            ),
        Card::named("Calls and other apps")
            .line(
                "Go on after a call resume phone",
                rows.switch("call-resumes", "Go on after a call", None, own.call_resumes, p, |session, on, cx| {
                    session.change_own(|own| own.call_resumes = on, cx)
                }),
            )
            .line_if(more && !own.mixes, "Notifications messages short sounds duck quieter lower volume", || {
                rows.pick("notices", "Short sounds", notices, &own.notices, p, |session, notices, cx| {
                    session.change_own(|own| own.notices = notices, cx)
                })
                .into_any_element()
            })
            .line_if(more, "Play along with other apps audio focus mix", || {
                rows.switch(
                    "mixes",
                    "Play along with other apps",
                    Some("Only a call stops the music. Android 12 or later"),
                    own.mixes,
                    p,
                    |session, on, cx| session.change_own(|own| own.mixes = on, cx),
                )
                .into_any_element()
            })
            .line_if(more, "Pause at volume zero mute silence", || {
                rows.switch(
                    "silence-pauses",
                    "Pause at volume zero",
                    Some("And go on when it is turned up again"),
                    own.silence_pauses,
                    p,
                    |session, on, cx| session.change_own(|own| own.silence_pauses = on, cx),
                )
                .into_any_element()
            }),
    ]
}

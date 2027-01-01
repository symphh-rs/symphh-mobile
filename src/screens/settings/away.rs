//! Headphones, the notification and the sleep timer.

use std::rc::Rc;
use std::time::Instant;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::Card;
use crate::look::material::Palette;
use crate::phone;
use crate::screens::setting::{Rows, row};
use crate::screens::{Hub, Sheet};
use crate::session::away::said_sleep;
use crate::session::{Session, Sleep};

/// What the sleep timer offers, in minutes.
const MINUTES: [u64; 6] = [15, 30, 45, 60, 90, 120];
/// The most of them, and of songs, that can be asked for.
const MOST_MINUTES: u32 = 720;
const MOST_SONGS: u32 = 50;
/// In seconds.
const FADES: [(&str, u32); 5] = [("Off", 0), ("10 s", 10), ("30 s", 30), ("1 min", 60), ("5 min", 300)];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let own = &session.own;
    let (hub, more) = (rows.hub.clone(), phone::HAS_MORE);
    let sleep = SharedString::from(said_sleep(session.sleep(), Instant::now()));
    vec![
        Card::named("Headphones")
            .line(
                "Pause when they come out unplug disconnect",
                rows.switch("unplug-pauses", "Pause when they come out", None, own.unplug_pauses, p, |session, on, cx| {
                    session.change_own(|own| own.unplug_pauses = on, cx)
                }),
            )
            .line_if(
                more,
                "Play when they go in plug resume",
                || rows.switch(
                    "plug-plays",
                    "Play when they go back in",
                    Some("Only what stopped when they came out"),
                    own.plug_plays,
                    p,
                    |session, on, cx| session.change_own(|own| own.plug_plays = on, cx),
                ).into_any_element(),
            )
            .line_if(
                more,
                "Play when Bluetooth connects car speaker autoplay",
                || rows.switch(
                    "bluetooth-plays",
                    "Play when Bluetooth connects",
                    Some("As long as sympHH is open"),
                    own.bluetooth_plays,
                    p,
                    |session, on, cx| session.change_own(|own| own.bluetooth_plays = on, cx),
                ).into_any_element(),
            ),
        Card::named("Notification and lock screen")
            .line(
                "Cover picture artwork",
                rows.switch("notice-cover", "Cover", None, own.notice_cover, p, |session, on, cx| {
                    session.change_own(|own| own.notice_cover = on, cx)
                }),
            )
            .line_if(
                more,
                "Like button heart",
                || rows.switch("notice-like", "Like button", None, own.notice_like, p, |session, on, cx| {
                    session.change_own(|own| own.notice_like = on, cx)
                }).into_any_element(),
            )
            .line_if(
                more,
                "Shuffle button",
                || rows.switch("notice-shuffle", "Shuffle button", None, own.notice_shuffle, p, |session, on, cx| {
                    session.change_own(|own| own.notice_shuffle = on, cx)
                }).into_any_element(),
            ),
        Card::named("Sleep timer")
            .line(
                "Stop playing minutes songs night",
                rows.leads("sleep", "Stop playing", None, Some(sleep), p, move |window, cx| pick_sleep(&hub, window, cx)),
            )
            .line(
                "Finish the song first",
                rows.switch("sleep-finishes", "Finish the song first", None, own.sleep_finishes, p, |session, on, cx| {
                    session.change_own(|own| own.sleep_finishes = on, cx)
                }),
            )
            .line(
                "Fade out quieter sleep",
                v_flex()
                    .pb(px(4.))
                    .gap(px(4.))
                    .child(row("Fade out", Some("The music gets quieter before the timer ends.".into()), None, p))
                    .child(rows.pills("sleep-fade", &FADES, own.sleep_fade, true, p, |session, secs, cx| {
                        session.change_own(|own| own.sleep_fade = secs, cx)
                    })),
            ),
    ]
}

/// Ask when the music is to stop.
pub fn pick_sleep(hub: &Hub, window: &mut Window, cx: &mut App) {
    let asked = hub.clone();
    let mut options: Vec<SharedString> = vec!["Off".into(), "After this song".into(), "After a number of songs".into()];
    options.extend(MINUTES.iter().map(|minutes| SharedString::from(format!("In {minutes} minutes"))));
    options.push("In a number of minutes".into());
    let pick = Sheet::Pick {
        title: "Sleep timer".into(),
        options: options.into(),
        chosen: match hub.session.read(cx).sleep() {
            Sleep::Never => 0,
            Sleep::AfterSongs(0 | 1) => 1,
            Sleep::AfterSongs(_) => 2,
            // The time that is left is none of these any more.
            Sleep::At(_) => usize::MAX,
        },
        on_pick: Rc::new(move |n, window, cx| {
            let session = &asked.session;
            match n {
                0 => session.update(cx, |session, cx| session.stay_awake(cx)),
                1 => session.update(cx, |session, cx| session.sleep_after(1, cx)),
                2 => asked.sheet(ask_songs(session), window, cx),
                n => match MINUTES.get(n - 3) {
                    Some(&minutes) => session.update(cx, |session, cx| session.sleep_in(minutes, cx)),
                    None => asked.sheet(ask_minutes(session), window, cx),
                },
            }
        }),
    };
    hub.sheet(pick, window, cx);
}

fn ask_songs(session: &Entity<Session>) -> Sheet {
    let session = session.clone();
    Sheet::Number {
        title: "Stop after how many songs?".into(),
        label: "Songs, with this one: 1 to 50",
        most: MOST_SONGS,
        on_done: Rc::new(move |songs, _, cx| session.update(cx, |session, cx| session.sleep_after(songs, cx))),
    }
}

fn ask_minutes(session: &Entity<Session>) -> Sheet {
    let session = session.clone();
    Sheet::Number {
        title: "Stop in how many minutes?".into(),
        label: "Minutes: 1 to 720",
        most: MOST_MINUTES,
        on_done: Rc::new(move |minutes, _, cx| session.update(cx, |session, cx| session.sleep_in(minutes.into(), cx))),
    }
}

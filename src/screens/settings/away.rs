//! Headphones, the notification and the sleep timer.

use std::time::Instant;

use gpui_kit::*;

use super::Card;
use crate::look::material::Palette;
use crate::phone;
use crate::screens::setting::Rows;
use crate::screens::{Hub, Sheet};
use crate::session::away::said_sleep;
use crate::session::{Session, Sleep};

/// What the sleep timer offers, in minutes.
const MINUTES: [u64; 6] = [15, 30, 45, 60, 90, 120];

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
                "Stop playing minutes night",
                rows.leads("sleep", "Stop playing", None, Some(sleep), p, move |window, cx| pick_sleep(&hub, window, cx)),
            )
            .line(
                "Finish the song first",
                rows.switch("sleep-finishes", "Finish the song first", None, own.sleep_finishes, p, |session, on, cx| {
                    session.change_own(|own| own.sleep_finishes = on, cx)
                }),
            ),
    ]
}

/// Ask when the music is to stop.
pub fn pick_sleep(hub: &Hub, window: &mut Window, cx: &mut App) {
    let session = hub.session.clone();
    let set = session.read(cx).sleep();
    let mut options: Vec<SharedString> = vec!["Off".into(), "After this song".into()];
    options.extend(MINUTES.iter().map(|minutes| SharedString::from(format!("In {minutes} minutes"))));
    let pick = Sheet::Pick {
        title: "Sleep timer".into(),
        options: options.into(),
        chosen: match set {
            Sleep::Never => 0,
            Sleep::AfterSong => 1,
            // The time that is left is none of these any more.
            Sleep::At(_) => usize::MAX,
        },
        on_pick: std::rc::Rc::new(move |n, _, cx| {
            session.update(cx, |session, cx| match n {
                0 => session.stay_awake(cx),
                1 => session.sleep_after_song(cx),
                n => session.sleep_in(MINUTES[n - 2], cx),
            })
        }),
    };
    hub.sheet(pick, window, cx);
}

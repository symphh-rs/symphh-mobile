//! The small player, the big one, its seek bar, and what a tap on a song does.

use gpui_kit::IntoElement as _;

use super::Card;
use crate::look::material::Palette;
use crate::screens::setting::Rows;
use crate::session::{MiniButtons, OpensOn, RowSwipe, Session, TapPlays, Twice};

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let (settings, own) = (&session.settings, &session.own);
    let buttons = vec![
        ("Play".into(), MiniButtons::Play),
        ("Play and next".into(), MiniButtons::PlayNext),
        ("Previous, play and next".into(), MiniButtons::All),
    ];
    let twice =
        vec![("Nothing".into(), Twice::Nothing), ("Likes the song".into(), Twice::Like), ("Plays or pauses".into(), Twice::Pause), ("Jumps back or ahead".into(), Twice::Jump)];
    let opens = vec![
        ("The last page".into(), OpensOn::Last),
        ("Player".into(), OpensOn::Player),
        ("Lyrics".into(), OpensOn::Lyrics),
        ("Queue".into(), OpensOn::Queue),
        ("Visualiser".into(), OpensOn::Visualiser),
    ];
    let taps = vec![
        ("Plays the list from it".into(), TapPlays::List),
        ("Plays only it".into(), TapPlays::One),
        ("Plays it next".into(), TapPlays::Next),
    ];
    let swipes = vec![
        ("Nothing".into(), RowSwipe::Nothing),
        ("Plays it next".into(), RowSwipe::PlayNext),
        ("Adds it to the queue".into(), RowSwipe::Queue),
        ("Likes it".into(), RowSwipe::Like),
        ("Adds it to a playlist".into(), RowSwipe::Playlist),
    ];
    vec![
        Card::named("Small player")
            .line(
                "Swipe sideways to skip next previous",
                rows.switch("mini-swipe", "Swipe sideways to skip", None, own.mini_swipe, p, |session, on, cx| {
                    session.change_own(|own| own.mini_swipe = on, cx)
                }),
            )
            .line(
                "Buttons play next previous",
                rows.pick("mini-buttons", "Buttons", buttons, &own.mini_buttons, p, |session, buttons, cx| {
                    session.change_own(|own| own.mini_buttons = buttons, cx)
                }),
            ),
        Card::named("Big player")
            .line(
                "Swipe the cover to skip next previous",
                rows.switch("cover-swipe", "Swipe the cover to skip", None, own.cover_swipe, p, |session, on, cx| {
                    session.change_own(|own| own.cover_swipe = on, cx)
                }),
            )
            .line(
                "Double tap the cover twice like pause jump seek",
                rows.pick("cover-twice", "Double tap the cover", twice, &own.cover_twice, p, |session, twice, cx| {
                    session.change_own(|own| own.cover_twice = twice, cx)
                }),
            )
            .line(
                "Opens when you tap a song starts",
                rows.switch("opens-itself", "Opens when you tap a song", None, own.opens_by_itself, p, |session, on, cx| {
                    session.change_own(|own| own.opens_by_itself = on, cx)
                }),
            )
            .line(
                "Opens on last page lyrics queue visualiser",
                rows.pick("opens-on", "Opens on", opens, &own.opens_on, p, |session, opens, cx| {
                    session.change_own(|own| own.opens_on = opens, cx)
                }),
            )
            .line_if(own.opens_on == OpensOn::Last, "Opens on the last page after a restart remember keep", || {
                rows.switch("keeps-side", "Keep the last page", Some("Also after a restart"), own.keeps_side, p, |session, on, cx| {
                    session.change_own(|own| own.keeps_side = on, cx)
                })
                .into_any_element()
            })
            .line(
                "Hold Previous or Next to wind fast forward rewind seek long press",
                rows.switch(
                    "hold-seeks",
                    "Hold Previous or Next to wind",
                    Some("In steps of 5 seconds, ever quicker"),
                    own.hold_seeks,
                    p,
                    |session, on, cx| session.change_own(|own| own.hold_seeks = on, cx),
                ),
            )
            .line(
                "Format and bitrate over the cover quality",
                rows.switch("player-quality", "Format and bitrate", Some("Over the cover"), own.player_quality, p, |session, on, cx| {
                    session.change_own(|own| own.player_quality = on, cx)
                }),
            ),
        Card::named("Seek bar")
            .line(
                "Wave wavy progress",
                rows.switch("wavy", "Wave", None, settings.wavy_seek, p, |session, on, cx| {
                    session.change_settings(|settings| settings.wavy_seek = on, cx)
                }),
            )
            .line(
                "Flowing colours animate progress",
                rows.switch("flowing", "Flowing colours", None, settings.animate_progress, p, |session, on, cx| {
                    session.change_settings(|settings| settings.animate_progress = on, cx)
                }),
            )
            .line(
                "Time left remaining in place of length duration",
                rows.switch("time-left", "Time left", Some("Or tap the length in the player"), own.time_left, p, |session, on, cx| {
                    session.change_own(|own| own.time_left = on, cx)
                }),
            ),
        Card::named("Lists")
            .line(
                "Tapping a song plays the list queue next",
                rows.pick("tap-plays", "Tapping a song", taps, &own.tap_plays, p, |session, taps, cx| {
                    session.change_own(|own| own.tap_plays = taps, cx)
                }),
            )
            .line(
                "Swiping a song right sideways gesture play next queue like playlist",
                rows.pick("row-swipe-right", "Swiping a song right", swipes.clone(), &own.row_swipe_right, p, |session, does, cx| {
                    session.change_own(|own| own.row_swipe_right = does, cx)
                }),
            )
            .line(
                "Swiping a song left sideways gesture play next queue like playlist",
                rows.pick("row-swipe-left", "Swiping a song left", swipes, &own.row_swipe_left, p, |session, does, cx| {
                    session.change_own(|own| own.row_swipe_left = does, cx)
                }),
            ),
    ]
}

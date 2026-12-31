//! Where the music comes from, and what is asked for or told online.

use gpui_kit::*;
use symphh_engine::words::plural;

use super::Card;
use crate::look::material::Palette;
use crate::screens::Page;
use crate::screens::setting::Rows;
use crate::session::Session;

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let settings = &session.settings;
    let hub = rows.hub.clone();
    let sources = match session.sources.len() {
        0 => "None yet".into(),
        some => format!("{} / {}", plural(some, "source"), plural(session.library.shown_tracks, "track")),
    };
    vec![
        Card::new().line(
            "Sources servers Navidrome Subsonic Jellyfin phone music folder",
            rows.leads("sources", "Sources", Some(sources.into()), None, p, move |window, cx| hub.open(Page::Sources, window, cx)),
        ),
        Card::named("Online")
            .line("Fetch missing lyrics and covers online", draw_fetch(rows, session, p))
            .line(
                "Scrobble to your server last.fm plays count",
                rows.switch(
                    "scrobble",
                    "Scrobble to your server",
                    Some("Tells it what you play"),
                    settings.scrobble,
                    p,
                    |session, on, cx| session.set_scrobbling(on, cx),
                ),
            ),
    ]
}

/// One switch for lyrics and covers, on both their pages.
pub fn draw_fetch(rows: &Rows, session: &Session, p: Palette) -> Stateful<Div> {
    rows.switch(
        "auto-fetch",
        "Fetch missing lyrics and covers",
        Some("Looks online by title, artist and album"),
        session.settings.auto_fetch,
        p,
        |session, on, cx| session.change_settings(|settings| settings.auto_fetch = on, cx),
    )
}

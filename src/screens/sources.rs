//! Where the music comes from.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{SourceConfig, SourceKind};

use super::{Hub, Page, Sheet};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{PHONE_MUSIC, Session, Status};

pub struct Sources {
    hub: Hub,
}

impl Sources {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }

    fn draw_source(&self, n: usize, source: &SourceConfig, p: Palette, cx: &App) -> AnyElement {
        let session = self.hub.session.read(cx);
        let failed = why_failed(session, &source.id);
        let (hub, id) = (self.hub.clone(), source.id.clone());
        let (switched, switched_id, on) = (self.hub.clone(), source.id.clone(), source.enabled);
        parts::row(("source", n), false, p)
            .h_auto()
            .min_h(parts::ROW)
            .py(px(7.))
            .pr_0()
            .gap_0()
            .on_click(move |_, window, cx| hub.sheet(Sheet::Source(id.clone()), window, cx))
            .child(picture(source, p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .ml_3()
                    .child(parts::two_lines(kind_of(source), said_of(session, source), p.on_surface, p).flex_none())
                    // In full it stands in the sheet that a tap opens.
                    .children(failed.map(|why| {
                        div().text_size(px(12.5)).line_height(relative(1.35)).text_color(p.error).line_clamp(2).child(why)
                    })),
            )
            .child(
                // A target of its own, larger than the switch looks.
                h_flex()
                    .id(("source-switch", n))
                    .flex_none()
                    .h(px(46.))
                    .pl_3()
                    .pr(px(10.))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        switched.session.update(cx, |session, cx| session.enable_source(&switched_id, !on, cx));
                    })
                    .child(parts::toggle(on, p)),
            )
            .into_any_element()
    }
}

impl Render for Sources {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        let rows: Vec<_> = session.sources.iter().enumerate().map(|(n, source)| self.draw_source(n, source, p, cx)).collect();
        let phone_music = session.source(PHONE_MUSIC).is_none().then(|| {
            let hub = self.hub.clone();
            parts::pill("phone-music", Some(Lucide::Folder), "Phone music", false, p)
                .on_click(move |_, _, cx| hub.session.update(cx, |session, cx| session.add_phone_music(cx)))
        });
        let where_to = if cfg!(target_os = "ios") {
            "Phone music plays the songs you put in the sympHH folder in the Files app.".to_string()
        } else {
            format!("Phone music plays the songs in {}.", session.place.music.display())
        };
        let hub = self.hub.clone();
        let note = |text: String| parts::quiet(text, p).px(SIDE).line_height(relative(1.5));
        v_flex().size_full().child(parts::page_bar(&self.hub, Some("Sources".into()), None, cx)).child(
            div()
                .id("sources")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pt(px(8.))
                .pb(px(24.) + self.hub.room_for_player(window, cx))
                .children(rows)
                .child(
                    h_flex()
                        .px(SIDE)
                        .mt(px(18.))
                        .mb(px(16.))
                        .gap(px(10.))
                        .child(
                            parts::pill("add-server", Some(Lucide::Plus), "Add server", true, p)
                                .on_click(move |_, window, cx| hub.open(Page::AddServer, window, cx)),
                        )
                        .children(phone_music),
                )
                .child(note(
                    "The switch hides a source's songs everywhere without removing it. Your password is used once to sign in and is never saved."
                        .into(),
                ))
                .child(note(where_to).pt(px(10.))),
        )
    }
}

/// The square with a source's icon in it, as large as a cover in a row.
pub(super) fn picture(source: &SourceConfig, p: Palette) -> Div {
    let name = if matches!(source.kind, SourceKind::Local { .. }) { Lucide::Folder } else { Lucide::Server };
    square(name, p.surface_container_highest, p.on_secondary_container)
}

pub(super) fn square(name: Lucide, back: Hsla, front: Hsla) -> Div {
    div()
        .flex_none()
        .size(px(46.))
        .rounded(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .bg(back)
        .child(parts::icon(name, 22., front))
}

/// What a source is, in a word or two.
pub(super) fn kind_of(source: &SourceConfig) -> &'static str {
    match source.kind {
        SourceKind::Local { .. } => "This phone",
        SourceKind::Subsonic { .. } => "Navidrome",
        SourceKind::Jellyfin { .. } => "Jellyfin",
    }
}

/// Where a source is, and how many songs it has or that it is being read.
/// The songs known from the last time stay, so their number does too when
/// reading failed.
fn said_of(session: &Session, source: &SourceConfig) -> String {
    let place = match (&source.kind, source.host()) {
        (_, Some(host)) => host,
        (SourceKind::Local { path }, _) if *path != session.place.music => match path.file_name() {
            Some(name) => format!("{} folder", name.to_string_lossy()),
            None => path.display().to_string(),
        },
        _ if cfg!(target_os = "ios") => "sympHH folder in Files".into(),
        _ => "Music folder".into(),
    };
    let state = match session.status.get(&source.id) {
        Some(Status::Syncing) => Some("reading…".to_string()),
        _ => session.songs_of(&source.id).map(songs),
    };
    match state {
        Some(state) => format!("{place} • {state}"),
        None => place,
    }
}

/// Why a source could not be read the last time. One that is switched off is
/// not asked for anything, so what went wrong before is of no interest.
pub(super) fn why_failed(session: &Session, id: &str) -> Option<String> {
    match session.status.get(id) {
        Some(Status::Failed(why)) if session.is_on(id) => Some(why.clone()),
        _ => None,
    }
}

/// "1 song", "5,038 songs".
pub(super) fn songs(count: usize) -> String {
    let digits = count.to_string();
    let mut said = String::new();
    for (n, digit) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    format!("{said} {}", if count == 1 { "song" } else { "songs" })
}

#[cfg(test)]
mod tests {
    use super::songs;

    #[test]
    fn songs_are_counted_in_words() {
        let said: Vec<String> = [0, 1, 30, 999, 5038, 1_204_000].into_iter().map(songs).collect();
        assert_eq!(said, ["0 songs", "1 song", "30 songs", "999 songs", "5,038 songs", "1,204,000 songs"]);
    }
}

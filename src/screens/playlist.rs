//! A playlist's page: the liked songs, one of your own, or a server's.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::TrackKey;
use symphh_engine::words::plural;

use super::lists::{self, facts, length, secs_of};
use super::{Hub, Page};
use crate::look::material::{Material as _, Palette};
use crate::look::parts;
use crate::session::Session;

pub struct Playlist {
    hub: Hub,
    page: Page,
    scroll: lists::Lines,
    /// The session has changed since the rest was made. Likes and playlists
    /// have no number that goes up with them, so then they are compared.
    stale: bool,
    rev: u64,
    /// The songs that are to be in it, and those of them the library has.
    keys: Option<Vec<TrackKey>>,
    songs: Rc<Vec<usize>>,
    faces: Vec<usize>,
    _watching: Subscription,
}

impl Playlist {
    pub fn new(hub: Hub, page: Page, _: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Page::ServerPlaylist { source, id } = &page {
            hub.session.update(cx, |session, cx| session.open_server_playlist(source, id, cx));
        }
        let watching = cx.observe(&hub.session, |this, _, _| this.stale = true);
        Self {
            hub,
            page,
            scroll: lists::new_list(),
            stale: true,
            rev: 0,
            keys: None,
            songs: Rc::default(),
            faces: Vec::new(),
            _watching: watching,
        }
    }

    fn refresh(&mut self, cx: &App) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let session = self.hub.session.read(cx);
        let keys = keys_of(session, &self.page);
        if self.rev == session.library_rev && self.keys.as_deref() == keys {
            return;
        }
        self.rev = session.library_rev;
        let mut songs = keys.map(|keys| session.held(keys)).unwrap_or_default();
        if self.page == Page::Liked {
            // The newest like is kept last and shown first.
            songs.reverse();
        }
        self.keys = keys.map(<[TrackKey]>::to_vec);
        self.faces = lists::faces(&session.library, &songs);
        self.songs = Rc::new(songs);
        lists::resize(&self.scroll, self.songs.len() + 2, |n| if n == 0 { px(230.) } else { parts::row_height() });
    }

    fn line(&mut self, n: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match n {
            0 => self.draw_head(cx.m3(), cx).into_any_element(),
            n if n <= self.songs.len() => {
                div().w_full().child(self.hub.song(("song", n), &self.songs, n - 1, None, cx)).into_any_element()
            }
            _ => div().h(lists::END).into_any_element(),
        }
    }

    fn draw_head(&self, p: Palette, cx: &App) -> Div {
        let session = self.hub.session.read(cx);
        let library = &session.library;
        let (size, radius) = (lists::HEAD_PICTURE, px(18.));
        let picture = match self.page {
            Page::Liked if self.songs.is_empty() => lists::sign(Lucide::Heart, size, radius, p.primary, p.on_primary),
            _ => lists::collage(library, &self.faces, size, radius, p),
        };
        let name = name_of(session, &self.page).unwrap_or_default();
        let said = match self.keys {
            Some(_) => facts([plural(self.songs.len(), "song"), length(secs_of(library, &self.songs))]),
            None => String::new(),
        };
        let words = v_flex().child(lists::head_name(name, 23.)).child(lists::small(said, p).mt(px(4.)));
        let page = v_flex().w_full().child(lists::head(picture, words));
        if self.songs.is_empty() {
            let text = nothing_text(&self.page, self.keys.as_ref().map(Vec::len), is_loading(session, &self.page));
            return page.child(parts::quiet(text, p).px(parts::SIDE).pt(px(22.)).line_height(relative(1.5)));
        }
        page.child(lists::play_buttons(&self.hub, &self.songs, p))
    }
}

/// The songs a playlist is to have, in the order they are kept. `None` when
/// there is no such playlist, or a server was not asked for its songs yet.
fn keys_of<'a>(session: &'a Session, page: &Page) -> Option<&'a [TrackKey]> {
    match page {
        Page::Liked => Some(&session.collections.liked),
        Page::Playlist(id) => {
            let list = session.collections.playlists.iter().find(|list| list.id == *id)?;
            Some(&list.tracks)
        }
        Page::ServerPlaylist { source, id } => session.playlists.get(source)?.songs.get(id).map(Vec::as_slice),
        _ => None,
    }
}

/// What it is called, or nothing when it is gone.
fn name_of(session: &Session, page: &Page) -> Option<String> {
    match page {
        Page::Liked => Some("Liked songs".into()),
        Page::Playlist(id) => session.collections.playlists.iter().find(|list| list.id == *id).map(|list| list.name.clone()),
        Page::ServerPlaylist { source, id } => {
            let kept = session.playlists.get(source).filter(|_| session.is_shown(source))?;
            kept.lists.iter().find(|list| list.id == *id).map(|list| list.name.clone())
        }
        _ => None,
    }
}

/// Whether it is among the playlists that are shown.
pub(super) fn is_listed(session: &Session, page: &Page) -> bool {
    match page {
        Page::Playlist(id) => session.own_playlists().any(|list| list.id == *id),
        page => name_of(session, page).is_some(),
    }
}

fn is_loading(session: &Session, page: &Page) -> bool {
    matches!(page, Page::ServerPlaylist { source, id } if session.is_fetching_playlist(source, id))
}

/// Why no songs show. `kept` is how many there are to be, if that is known.
fn nothing_text(page: &Page, kept: Option<usize>, loading: bool) -> &'static str {
    match (page, kept) {
        (_, None) if loading => "Loading its songs…",
        (_, None) => "Its songs could not be loaded. Open it again to try once more.",
        (Page::Liked, Some(0)) => "Songs you like show here. Hold a song for its menu, and tap Like.",
        (Page::Playlist(_), Some(0)) => "Nothing in it yet. Hold a song for its menu, and tap Add to playlist.",
        (_, Some(0)) => "This playlist is empty on the server.",
        (_, Some(_)) => "Its songs are from sources that are not shown or could not be read yet.",
    }
}

impl Render for Playlist {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        let p = cx.m3();
        let name = name_of(self.hub.session.read(cx), &self.page);
        let more = name.clone().filter(|_| !self.songs.is_empty()).map(|name| {
            let (hub, songs) = (self.hub.clone(), self.songs.clone());
            lists::more_button(p, move |window, cx| {
                lists::songs_menu(&hub, name.clone(), plural(songs.len(), "song"), &songs, window, cx);
            })
        });
        let body = match name {
            Some(_) => lists::draw(&self.scroll, &self.hub, Self::line, window, cx),
            None => parts::empty(Lucide::ListMusic, "This playlist is not here", "It may have been deleted, or its source is not shown.", p)
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.hub, None, more, cx))
            .child(div().w_full().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::nothing_text;
    use crate::screens::Page;

    #[test]
    fn a_page_without_songs_says_why() {
        let server = Page::ServerPlaylist { source: "s".into(), id: "1".into() };
        assert!(nothing_text(&server, None, true).starts_with("Loading"));
        assert!(nothing_text(&server, None, false).contains("could not"));
        assert!(nothing_text(&server, Some(0), true).contains("empty"), "known from before, and asked again");
        let elsewhere = nothing_text(&Page::Liked, Some(3), false);
        assert!(elsewhere.contains("not shown"), "liked songs of another source, which is not to be called off");
    }
}

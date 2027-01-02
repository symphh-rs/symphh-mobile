//! The Playlists tab: the liked songs, your own playlists, and those your
//! servers keep.

use std::collections::HashMap;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::Playlist;
use symphh_engine::library::TrackKey;
use symphh_engine::sources::subsonic::PlaylistInfo;
use symphh_engine::words::plural;

use super::lists::{self, length, secs_of};
use super::{Hub, Page};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{ServerPlaylists, Session};

/// The size and the rounding of the picture in a row.
const PICTURE: (Pixels, Pixels) = (px(46.), px(9.));

/// A playlist as the page lists it.
struct Entry {
    page: Page,
    name: String,
    /// How many songs it has.
    songs: usize,
    /// How long they take, 0 when that is not known.
    secs: u32,
    /// The songs its picture is made of, as places in the library.
    faces: Vec<usize>,
    /// The songs that can be played now.
    held: Vec<usize>,
}

/// What the page has from top to bottom.
enum Line {
    Head,
    Liked,
    Heading(&'static str),
    /// A server's part, by the server's name.
    Server(String),
    Note(String),
    /// By its place among the entries.
    List(usize),
    End,
}

pub struct Playlists {
    hub: Hub,
    scroll: lists::Lines,
    /// The session has changed since the rest was made: see `refresh`.
    stale: bool,
    made: Option<Made>,
    liked: (usize, u32),
    entries: Vec<Entry>,
    lines: Vec<Line>,
    _watching: Subscription,
}

/// What the page was made from. Likes and playlists have no number that goes
/// up with them, so they are compared as they are.
struct Made {
    rev: u64,
    liked: Vec<TrackKey>,
    own: Vec<Playlist>,
    servers: Vec<Server>,
}

/// What one server keeps, by the id of its source.
struct Server {
    id: String,
    lists: Vec<PlaylistInfo>,
    songs: HashMap<String, Vec<TrackKey>>,
    error: Option<String>,
}

/// The servers that are shown, with what is known of their playlists.
fn servers(session: &Session) -> impl Iterator<Item = (&str, &ServerPlaylists)> {
    session.shown_sources().filter_map(|source| Some((source.id.as_str(), session.playlists.get(&source.id)?)))
}

impl Made {
    fn of(session: &Session) -> Self {
        let server = |(id, kept): (&str, &ServerPlaylists)| Server {
            id: id.into(),
            lists: kept.lists.clone(),
            songs: kept.songs.clone(),
            error: kept.error.clone(),
        };
        Self {
            rev: session.library_rev,
            liked: session.collections.liked.clone(),
            own: session.own_playlists().cloned().collect(),
            servers: servers(session).map(server).collect(),
        }
    }

    /// Whether it would come out the same now.
    fn still_fits(&self, session: &Session) -> bool {
        self.rev == session.library_rev
            && self.liked == session.collections.liked
            && session.own_playlists().eq(&self.own)
            && servers(session).count() == self.servers.len()
            && servers(session).zip(&self.servers).all(|((id, kept), was)| {
                was.id == id && was.lists == kept.lists && was.songs == kept.songs && was.error == kept.error
            })
    }
}

impl Playlists {
    pub fn new(hub: Hub, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = cx.observe(&hub.session, |this, _, _| this.stale = true);
        Self {
            hub,
            scroll: lists::new_list(),
            stale: true,
            made: None,
            liked: (0, 0),
            entries: Vec::new(),
            lines: Vec::new(),
            _watching: watching,
        }
    }

    fn refresh(&mut self, cx: &App) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let session = self.hub.session.read(cx);
        if self.made.as_ref().is_some_and(|made| made.still_fits(session)) {
            return;
        }
        let made = Made::of(session);
        let library = &session.library;
        let liked = session.liked();
        self.liked = (liked.len(), secs_of(library, &liked));
        self.entries.clear();
        self.lines = vec![Line::Head, Line::Liked];
        if !made.own.is_empty() {
            self.lines.push(Line::Heading("Your playlists"));
        }
        for list in &made.own {
            let held = session.held(&list.tracks);
            self.lines.push(Line::List(self.entries.len()));
            self.entries.push(Entry {
                page: Page::Playlist(list.id.clone()),
                name: list.name.clone(),
                songs: held.len(),
                secs: secs_of(library, &held),
                faces: lists::faces(library, &held),
                held,
            });
        }
        for server in &made.servers {
            if server.lists.is_empty() && server.error.is_none() {
                continue;
            }
            self.lines.push(Line::Server(session.name_of(&server.id)));
            if let Some(reason) = &server.error {
                self.lines.push(Line::Note(format!("Its playlists could not be loaded. {reason}")));
            }
            for list in &server.lists {
                let held = session.server_playlist(&server.id, &list.id).unwrap_or_default();
                self.lines.push(Line::List(self.entries.len()));
                self.entries.push(Entry {
                    page: Page::ServerPlaylist { source: server.id.clone(), id: list.id.clone() },
                    name: list.name.clone(),
                    songs: list.songs,
                    // Of a part of its songs the length would be wrong.
                    secs: if held.len() == list.songs { secs_of(library, &held) } else { 0 },
                    // Drawn with one cover, to tell them from your own.
                    faces: held.first().copied().into_iter().collect(),
                    held,
                });
            }
        }
        self.lines.push(Line::End);
        self.made = Some(made);
        lists::resize(&self.scroll, self.lines.len(), |n| match self.lines[n] {
            Line::End => lists::END,
            _ => parts::row_height(),
        });
    }

    fn line(&mut self, n: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.m3();
        match self.lines.get(n).unwrap_or(&Line::End) {
            Line::Head => div()
                .w_full()
                .px(SIDE)
                .pt(px(6.))
                .pb(px(10.))
                .child(parts::headline("Playlists", 30.).line_height(px(44.)))
                .into_any_element(),
            Line::Liked => self.draw_liked(p),
            Line::Heading(text) => parts::section(*text).w_full().into_any_element(),
            Line::Server(name) => h_flex()
                .w_full()
                .px(SIDE)
                .pt(px(18.))
                .pb(px(10.))
                .gap_2()
                .child(parts::icon(Lucide::Server, 17., p.on_surface_variant))
                .child(parts::headline(name.clone(), 18.).min_w_0().truncate())
                .into_any_element(),
            Line::Note(text) => {
                parts::quiet(text.clone(), p).w_full().px(SIDE).pb(px(8.)).line_height(relative(1.4)).into_any_element()
            }
            Line::List(n) => match self.entries.get(*n) {
                Some(entry) => self.draw_entry(*n, entry, p, cx),
                None => div().into_any_element(),
            },
            Line::End => div().h(lists::END).into_any_element(),
        }
    }

    fn draw_liked(&self, p: Palette) -> AnyElement {
        let (songs, secs) = self.liked;
        let (size, radius) = (PICTURE.0, px(12.));
        let (open, menu) = (self.hub.clone(), self.hub.clone());
        let row = parts::row("liked", false, p)
            .on_click(move |_, window, cx| open.open(Page::Liked, window, cx))
            .map(|row| {
                parts::long_press(row, move |window, cx| {
                    let songs = menu.session.read(cx).liked();
                    if !songs.is_empty() {
                        lists::songs_menu(&menu, "Liked songs".into(), plural(songs.len(), "song"), &songs, window, cx);
                    }
                })
            })
            .child(lists::sign(Lucide::Heart, size, radius, p.primary, p.on_primary))
            .child(parts::two_lines("Liked songs", plural(songs, "song"), p.on_surface, p))
            .child(time(secs, p));
        div().w_full().child(row).into_any_element()
    }

    fn draw_entry(&self, n: usize, entry: &Entry, p: Palette, cx: &App) -> AnyElement {
        let library = &self.hub.session.read(cx).library;
        let (open, page) = (self.hub.clone(), entry.page.clone());
        let (menu, name, songs) = (self.hub.clone(), entry.name.clone(), entry.held.clone());
        let row = parts::row(("playlist", n), false, p)
            .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
            .map(|row| {
                parts::long_press(row, move |window, cx| {
                    // Of a server's that was never opened no songs are known.
                    if !songs.is_empty() {
                        lists::songs_menu(&menu, name.clone(), plural(songs.len(), "song"), &songs, window, cx);
                    }
                })
            })
            .child(lists::collage(library, &entry.faces, PICTURE.0, PICTURE.1, p))
            .child(parts::two_lines(entry.name.clone(), plural(entry.songs, "song"), p.on_surface, p))
            .child(time(entry.secs, p));
        div().w_full().child(row).into_any_element()
    }
}

/// The length at the end of a row.
fn time(secs: u32, p: Palette) -> Div {
    parts::quiet(length(secs), p).flex_none().text_size(px(12.5))
}

impl Render for Playlists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        v_flex().size_full().child(lists::draw(&self.scroll, &self.hub, Self::line, window, cx))
    }
}

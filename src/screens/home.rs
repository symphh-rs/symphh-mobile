//! The Home tab: what is new in the library, and the way to the sources and
//! the settings. Before there is any music it says how to get some.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::words::plural;

use super::lists::{self, facts};
use super::{Hub, Page};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{Session, Status};

/// How many albums and songs Home shows of the newest. The rest is in the
/// Library, in the same order.
const ALBUMS: usize = 20;
const SONGS: usize = 30;

/// The lines before the first song: the head, the albums, the songs' heading.
const BEFORE: usize = 3;

pub struct Home {
    hub: Hub,
    scroll: ListState,
    albums_scroll: ScrollHandle,
    /// The state of the library that the two lists were made from.
    rev: Option<u64>,
    albums: Rc<Vec<usize>>,
    songs: Rc<Vec<usize>>,
}

impl Home {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            hub,
            scroll: lists::new_list(),
            albums_scroll: ScrollHandle::new(),
            rev: None,
            albums: Rc::default(),
            songs: Rc::default(),
        }
    }

    fn refresh(&mut self, cx: &App) {
        let session = self.hub.session.read(cx);
        if self.rev == Some(session.library_rev) {
            return;
        }
        self.rev = Some(session.library_rev);
        self.albums = Rc::new(session.library.recent_albums.iter().take(ALBUMS).copied().collect());
        self.songs = Rc::new(session.library.recent_tracks.iter().take(SONGS).copied().collect());
        lists::resize(&self.scroll, BEFORE + self.songs.len() + 1);
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match n {
            0 => self.draw_head(cx).into_any_element(),
            1 => div()
                .w_full()
                .child(parts::section("Recently added"))
                .child(lists::album_strip(
                    "recent-albums",
                    &self.albums,
                    &self.albums_scroll,
                    &self.hub,
                    |album| album.artist.clone(),
                    window,
                    cx,
                ))
                .into_any_element(),
            2 => parts::section("New tracks").w_full().into_any_element(),
            n if n - BEFORE < self.songs.len() => {
                let n = n - BEFORE;
                div().w_full().child(self.hub.song(("new", n), &self.songs, n, None, cx)).into_any_element()
            }
            _ => div().h(lists::END).into_any_element(),
        }
    }

    /// The name of the page with the two icons, how much music there is, and
    /// what of it is still missing.
    fn draw_head(&self, cx: &App) -> Div {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        let library = &session.library;
        let counts = (library.shown_tracks > 0).then(|| {
            let sources = plural(session.sources_on().count(), "source");
            facts([sources, plural(library.shown_albums, "album"), plural(library.shown_tracks, "track")])
        });
        let news = counts.is_some().then(|| unread(session)).into_iter().flatten().map(|(text, _)| text);
        let icon = |id: &'static str, name: Lucide, page: Page| {
            let hub = self.hub.clone();
            parts::icon_button(id, name, p.on_surface_variant, p)
                .on_click(move |_, window, cx| hub.open(page.clone(), window, cx))
        };
        v_flex()
            .w_full()
            .pt(px(6.))
            .child(
                h_flex()
                    .w_full()
                    .pl(SIDE)
                    .pr(px(16.))
                    .child(parts::headline("Home", 30.).flex_1())
                    .child(icon("sources", Lucide::Server, Page::Sources))
                    .child(icon("settings", Lucide::Settings, Page::Settings)),
            )
            .children(counts.into_iter().chain(news).map(|line| parts::quiet(line, p).px(SIDE).line_height(relative(1.4))))
    }

    /// Nothing was added yet: what sympHH can play, to begin with either.
    fn draw_first_start(&self, p: Palette, cx: &App) -> Div {
        let folder = self.hub.session.read(cx).place.music.display().to_string();
        let phone = if cfg!(target_os = "ios") {
            "Plays the songs you put in the sympHH folder in the Files app.".to_string()
        } else {
            format!("Plays the songs in {folder}.")
        };
        let (server, music) = (self.hub.clone(), self.hub.clone());
        v_flex()
            .w_full()
            .child(
                v_flex()
                    .w_full()
                    .items_center()
                    .text_center()
                    .px(px(34.))
                    .pt(px(74.))
                    .pb(px(22.))
                    .child(svg().path("icons/symphh.svg").size(px(92.)).text_color(p.primary))
                    .child(parts::headline("Add your music", 25.).mt(px(14.)))
                    .child(
                        parts::quiet("Start with one of these. The other can be added later, under Sources.", p)
                            .mt(px(6.))
                            .max_w(px(250.))
                            .line_height(relative(1.5)),
                    ),
            )
            .child(
                way_in("add-server", Lucide::Server, "Add server", "Plays your library from Navidrome, Jellyfin or another Subsonic server.", p)
                    .on_click(move |_, window, cx| server.open(Page::AddServer, window, cx)),
            )
            .child(way_in("phone-music", Lucide::Folder, "Phone music", phone, p).on_click(move |_, _, cx| {
                music.session.update(cx, |session, cx| session.add_phone_music(cx));
            }))
            .child(div().h(lists::END))
    }
}

/// One of the ways to begin: an icon, its name, and what it does.
fn way_in(id: &'static str, picture: Lucide, name: &'static str, what: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .mx(px(12.))
        .mt(px(10.))
        .py(px(15.))
        .pl(px(16.))
        .pr(px(14.))
        .gap(px(14.))
        .rounded(px(20.))
        .bg(p.surface_container_low)
        .active(move |style| style.bg(p.surface_container_high))
        .child(lists::sign(picture, px(46.), px(12.), p.surface_container_highest, p.primary))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(15.5)).line_height(relative(1.4)).font_weight(FontWeight::MEDIUM).child(name))
                .child(
                    div()
                        .mt(px(1.))
                        .text_size(px(12.5))
                        .line_height(relative(1.4))
                        .text_color(p.on_surface_variant)
                        .child(what.into()),
                ),
        )
        .child(parts::icon(Lucide::ChevronRight, 20., p.on_surface_variant))
}

/// The sources nothing is known of yet, each with what there is to say about
/// it and whether it is still being read.
fn unread(session: &Session) -> Vec<(String, bool)> {
    session
        .sources_on()
        .filter(|source| session.songs_of(&source.id).is_none())
        .filter_map(|source| {
            let name = session.name_of(&source.id);
            match session.status.get(&source.id)? {
                Status::Syncing => Some((format!("Reading {name}…"), true)),
                Status::Failed(reason) => Some((format!("{name} could not be read. {reason}"), false)),
                Status::Ready => None,
            }
        })
        .collect()
}

/// What Home says when there are sources and no songs: a few words, and what
/// is behind it.
fn no_songs(session: &Session) -> (&'static str, String) {
    let unread = unread(session);
    let lines = || unread.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join("\n");
    if session.sources_on().next().is_none() {
        ("Your sources are off", "Switch one on under Sources, the first icon above.".into())
    } else if unread.iter().any(|(_, reading)| *reading) {
        ("Your music is on its way", lines())
    } else if !unread.is_empty() {
        ("Your music could not be read", lines())
    } else if cfg!(target_os = "ios") {
        ("No songs yet", "For music on this phone, put songs in the sympHH folder in the Files app and come back here.".into())
    } else {
        ("No songs yet", format!("For music on this phone, put songs in {}.", session.place.music.display()))
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        if session.library.shown_tracks > 0 {
            return lists::draw(&self.scroll, &self.hub, Self::line, window, cx);
        }
        let body = if session.sources.is_empty() {
            self.draw_first_start(p, cx)
        } else {
            let (title, text) = no_songs(session);
            parts::empty(Lucide::Music, title, text, p).pt(px(110.))
        };
        div()
            .id("home")
            .size_full()
            .pb(self.hub.room_for_player(window, cx))
            .overflow_y_scroll()
            .child(self.draw_head(cx))
            .child(body)
            .into_any_element()
    }
}

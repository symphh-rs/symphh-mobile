//! An artist's page: how much there is of them, their albums with the newest
//! first, and their songs in the same order.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::artist::{albums_newest_first, songs};
use symphh_engine::library::Library;
use symphh_engine::words::plural;

use super::Hub;
use super::lists::{self, facts, length, secs_of};
use crate::look::material::{Material as _, Palette};
use crate::look::parts;

/// The lines before the first song: the head, the albums, the songs' heading.
const BEFORE: usize = 3;

/// Where the artist is in the library, in which capitals make no difference.
pub(super) fn find(library: &Library, name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    library.artists.iter().position(|artist| artist.name.to_lowercase() == name)
}

pub struct Artist {
    hub: Hub,
    name: String,
    scroll: lists::Lines,
    albums_scroll: ScrollHandle,
    /// The state of the library that the rest was made from.
    rev: Option<u64>,
    place: Option<usize>,
    albums: Rc<Vec<usize>>,
    songs: Rc<Vec<usize>>,
}

impl Artist {
    pub fn new(hub: Hub, name: String, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            hub,
            name,
            scroll: lists::new_list(),
            albums_scroll: ScrollHandle::new(),
            rev: None,
            place: None,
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
        let library = &session.library;
        self.place = find(library, &self.name);
        let albums = self.place.map(|place| albums_newest_first(library, &library.artists[place])).unwrap_or_default();
        self.songs = Rc::new(songs(library, &albums));
        self.albums = Rc::new(albums);
        lists::resize(&self.scroll, BEFORE + self.songs.len() + 1, |n| match n {
            0 | 1 => px(230.),
            _ => parts::row_height(),
        });
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match n {
            0 => self.draw_head(cx.m3(), cx).into_any_element(),
            1 => div()
                .w_full()
                .child(parts::section("Albums").pt(px(14.)))
                .child(lists::album_strip(
                    "artist-albums",
                    &self.albums,
                    &self.albums_scroll,
                    &self.hub,
                    |album| album.year.map_or_else(|| plural(album.tracks.len(), "song"), |year| year.to_string()),
                    window,
                    cx,
                ))
                .into_any_element(),
            2 => parts::section("Songs").w_full().pt(px(14.)).into_any_element(),
            n if n - BEFORE < self.songs.len() => {
                let n = n - BEFORE;
                let album = |track: &symphh_engine::library::Track| track.album.clone();
                div().w_full().child(lists::song(("song", n), &self.songs, n, |_| None, album, &self.hub, cx)).into_any_element()
            }
            _ => div().h(lists::END).into_any_element(),
        }
    }

    fn draw_head(&self, p: Palette, cx: &App) -> Div {
        let library = &self.hub.session.read(cx).library;
        let Some((place, artist)) = self.place.and_then(|place| Some((place, library.artists.get(place)?))) else {
            return div();
        };
        let said = facts([
            plural(self.albums.len(), "album"),
            plural(self.songs.len(), "track"),
            length(secs_of(library, &self.songs)),
        ]);
        let words = v_flex().child(lists::head_name(artist.name.clone(), 25.)).child(lists::small(said, p).mt(px(4.)));
        v_flex()
            .w_full()
            .child(lists::head(lists::artist_picture(library, place, px(112.)), words).items_center())
            .child(lists::play_buttons(&self.hub, &self.songs, p))
    }
}

impl Render for Artist {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        if self.scroll.begin_anew(&self.hub, cx) {
            self.albums_scroll.set_offset(Point::default());
        }
        let p = cx.m3();
        let more = self.place.map(|place| {
            let hub = self.hub.clone();
            lists::more_button(p, move |window, cx| lists::artist_menu(&hub, place, window, cx))
        });
        let body = match self.place {
            Some(_) => lists::draw(&self.scroll, &self.hub, Self::line, window, cx),
            None => {
                let text = format!("No album here is by {}. Search finds songs they are only part of.", self.name);
                parts::empty(Lucide::MicVocal, "This artist is not here", text, p).into_any_element()
            }
        };
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.hub, None, more, cx))
            .child(div().w_full().flex_1().min_h_0().child(body))
    }
}

//! An artist's page: how much there is of them, what a server writes about
//! them, their albums with the newest first, and their songs in the same order.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::artist::{albums_newest_first, runs_over, songs};
use symphh_engine::words::plural;

use super::{Hub, Sheet, Slide};
use super::lists::{self, facts, length, secs_of};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};

/// The lines before the first song: the head, the albums, the songs' heading.
const BEFORE: usize = 3;
/// How many lines of a biography the page shows. The rest is a tap away.
const ABOUT: usize = 3;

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
    /// The biography coming in. `None` while there is none to show.
    about: Option<Slide>,
    /// How high it is, once it was laid out.
    about_high: Rc<Cell<Pixels>>,
    drawn: bool,
}

impl Artist {
    pub fn new(hub: Hub, name: String, _: &mut Window, cx: &mut Context<Self>) -> Self {
        hub.session.update(cx, |session, cx| session.ask_about(&name, cx));
        Self {
            hub,
            name,
            scroll: lists::new_list(),
            albums_scroll: ScrollHandle::new(),
            rev: None,
            place: None,
            albums: Rc::default(),
            songs: Rc::default(),
            about: None,
            about_high: Rc::default(),
            drawn: false,
        }
    }

    fn refresh(&mut self, cx: &App) {
        let session = self.hub.session.read(cx);
        if self.rev == Some(session.library_rev) {
            return;
        }
        self.rev = Some(session.library_rev);
        let library = &session.library;
        // As the library does it: capitals make no difference.
        let name = self.name.to_lowercase();
        self.place = library.artists.iter().position(|artist| artist.name.to_lowercase() == name);
        let albums = self.place.map(|place| albums_newest_first(library, &library.artists[place])).unwrap_or_default();
        self.songs = Rc::new(songs(library, &albums));
        self.albums = Rc::new(albums);
        lists::resize(&self.scroll, BEFORE + self.songs.len() + 1, |n| match n {
            0 | 1 => px(230.),
            _ => parts::row_height(),
        });
    }

    /// A biography may take a while to come. It makes room for itself then,
    /// but only while the page is at its top: nothing moves away under whoever
    /// has scrolled on.
    fn let_about_in(&mut self, window: &mut Window, cx: &App) {
        let there = self.hub.session.read(cx).about(&self.name).is_some();
        let top = self.scroll.logical_scroll_top();
        if !there {
            self.about = None;
        } else if self.about.is_none() && (!self.drawn || (top.item_ix == 0 && top.offset_in_item < px(1.))) {
            let mut slide = Slide::resting(if self.drawn { 0. } else { 1. });
            slide.go(1.);
            self.about = Some(slide);
        }
        self.drawn = true;
        if self.about.as_mut().is_some_and(Slide::step) {
            window.request_animation_frame();
        }
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match n {
            0 => self.draw_head(window.viewport_size().width, cx.m3(), cx).into_any_element(),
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

    fn draw_head(&self, wide: Pixels, p: Palette, cx: &App) -> Div {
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
            .children(self.draw_about(wide, p, cx))
    }

    /// The beginning of their biography and where it is from. A tap shows all.
    fn draw_about(&self, wide: Pixels, p: Palette, cx: &App) -> Option<Div> {
        let shown = self.about.as_ref()?.at;
        let about = self.hub.session.read(cx).about(&self.name)?.clone();
        let more = runs_over(&about.text, f32::from(wide - SIDE * 2.), ABOUT);
        let high = self.about_high.clone();
        let words = v_flex()
            .id("about")
            .relative()
            .flex_none()
            .w_full()
            .px(SIDE)
            .pt(px(6.))
            .pb(px(4.))
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(13.5))
                    .line_height(relative(1.5))
                    .line_clamp(ABOUT)
                    .text_ellipsis()
                    .child(about.text.clone()),
            )
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(lists::small(format!("From {}", about.from), p).min_w_0())
                    .when(more, |line| {
                        line.child(
                            div().flex_none().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(p.primary).child("More"),
                        )
                    }),
            )
            .child(canvas(move |bounds, _, _| high.set(bounds.size.height), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .when(more, |words| {
                let (hub, name) = (self.hub.clone(), SharedString::from(self.name.clone()));
                words.active(|words| words.opacity(0.7)).on_click(move |_, window, cx| {
                    hub.sheet(Sheet::About { name: name.clone(), about: about.clone() }, window, cx)
                })
            });
        let room = div().w_full().child(words);
        Some(if shown < 1. { room.h(self.about_high.get() * shown).overflow_hidden().opacity(shown) } else { room })
    }
}

impl Render for Artist {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        self.let_about_in(window, cx);
        let p = cx.m3();
        let more = self.place.map(|place| {
            let hub = self.hub.clone();
            lists::more_button(p, move |window, cx| lists::artist_menu(&hub, place, window, cx))
        });
        let body = match self.place {
            Some(_) => lists::draw(&self.scroll, &self.hub, Self::line, window, cx),
            None => {
                let text = format!("No album of your sources is by {}. Search finds songs they are only part of.", self.name);
                parts::empty(Lucide::MicVocal, "This artist is not here", text, p).into_any_element()
            }
        };
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.hub, None, more, cx))
            .child(div().w_full().flex_1().min_h_0().child(body))
    }
}

//! All of a section of Home: its albums, its songs or its artists.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use symphh_engine::home::{self, Section};
use symphh_engine::library::Track;
use symphh_engine::words::plural;

use super::Hub;
use super::library::{across, draw_albums, row_of};
use super::lists::{self, facts, length, secs_of};
use crate::look::material::Material as _;
use crate::look::parts::{self, SIDE};
use crate::session::Session;

/// The most songs of one kind, and of albums that were played.
const SONGS: usize = 200;

/// What a section is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Albums,
    Songs,
    Artists,
}

fn kind_of(section: Section) -> Kind {
    match section {
        Section::MostPlayed | Section::LikedLately | Section::NewTracks => Kind::Songs,
        Section::Artists => Kind::Artists,
        _ => Kind::Albums,
    }
}

pub struct SectionPage {
    hub: Hub,
    section: Section,
    kind: Kind,
    scroll: lists::Lines,
    /// The state of the library and of the history that the rest was made from.
    rev: Option<(u64, u64)>,
    /// What it shows, as places in the library.
    places: Rc<Vec<usize>>,
    /// The songs of all of that.
    songs: Rc<Vec<usize>>,
    /// How often each of the most played was.
    plays: Vec<u32>,
}

impl SectionPage {
    pub fn new(hub: Hub, section: Section, _: &mut Window, _: &mut Context<Self>) -> Self {
        let kind = kind_of(section);
        let (places, songs) = (Rc::default(), Rc::default());
        Self { hub, section, kind, scroll: lists::new_list(), rev: None, places, songs, plays: Vec::new() }
    }

    fn refresh(&mut self, width: Pixels, cx: &mut Context<Self>) {
        let session = self.hub.session.read(cx);
        let rev = (session.library_rev, session.history_rev);
        // What was dealt by chance stays when only something was played.
        let same = self.rev.is_some_and(|was| was == rev || (self.section == Section::Explore && was.0 == rev.0));
        if !same {
            self.rev = Some(rev);
            let places = self.places_of(cx);
            let library = &self.hub.session.read(cx).library;
            self.songs = Rc::new(match self.kind {
                Kind::Songs => places.clone(),
                Kind::Albums => places.iter().filter_map(|&album| library.albums.get(album)).flat_map(|album| album.tracks.clone()).collect(),
                Kind::Artists => Vec::new(),
            });
            self.places = Rc::new(places);
        }
        let across = self.across(cx);
        let lines = self.places.len().div_ceil(across) + 2;
        if !same || self.scroll.item_count() != lines {
            let line = if across > 1 { row_of(width, across) } else { parts::row_height() };
            lists::resize(&self.scroll, lines, |n| match n {
                0 => px(90.),
                n if n + 1 == lines => lists::END,
                _ => line,
            });
        }
    }

    fn places_of(&mut self, cx: &mut Context<Self>) -> Vec<usize> {
        if self.section == Section::Explore {
            return self.hub.session.update(cx, |session: &mut Session, _| {
                let all = session.library.shown_albums;
                home::picks(all, all, |below| session.roll(below))
            });
        }
        let session = self.hub.session.read(cx);
        let (library, history) = (&session.library, session.history());
        match self.section {
            Section::RecentlyAdded => library.recent_albums.clone(),
            Section::RecentlyReleased => home::released(library, library.albums.len()),
            Section::MostPlayed => {
                let most = home::most_played(library, history, SONGS);
                self.plays = most.iter().map(|(_, count)| *count).collect();
                most.into_iter().map(|(track, _)| track).collect()
            }
            Section::LikedLately => home::liked_lately(library, &session.collections.liked, SONGS),
            Section::NewTracks => library.recent_tracks.iter().take(SONGS).copied().collect(),
            Section::Artists => (0..library.artists.len()).collect(),
            _ => home::recent_albums(library, history, SONGS),
        }
    }

    /// How many stand beside each other on a line.
    fn across(&self, cx: &App) -> usize {
        match self.kind {
            Kind::Albums => across(self.hub.session.read(cx).own.albums_as),
            Kind::Songs | Kind::Artists => 1,
        }
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let across = self.across(cx);
        let Some(n) = n.checked_sub(1) else { return self.draw_head(cx).into_any_element() };
        if n >= self.places.len().div_ceil(across) {
            return div().h(lists::END).into_any_element();
        }
        let row = match self.kind {
            Kind::Albums if across > 1 => {
                return draw_albums(&self.hub, &self.places, n, across, window.viewport_size().width, cx).into_any_element();
            }
            Kind::Albums => lists::album_row(("album", n), self.places[n], &self.hub, cx),
            Kind::Artists => lists::artist_row(("artist", n), self.places[n], &self.hub, cx),
            Kind::Songs if self.section == Section::MostPlayed => {
                let plays = self.plays.get(n).copied().unwrap_or_default() as usize;
                let under = |track: &Track| facts([track.artist.clone(), plural(plays, "play")]);
                lists::song(("song", n), &self.places, n, |_| None, under, &self.hub, cx)
            }
            Kind::Songs => self.hub.song(("song", n), &self.places, n, None, cx),
        };
        div().w_full().child(row).into_any_element()
    }

    fn draw_head(&self, cx: &App) -> Div {
        let p = cx.m3();
        let count = self.places.len();
        let said = match self.kind {
            Kind::Albums => plural(count, "album"),
            Kind::Artists => plural(count, "artist"),
            Kind::Songs => facts([plural(count, "track"), length(secs_of(&self.hub.session.read(cx).library, &self.places))]),
        };
        v_flex()
            .w_full()
            .child(parts::quiet(said, p).px(SIDE).pb(px(if self.songs.is_empty() { 8. } else { 0. })))
            .when(!self.songs.is_empty(), |head| head.child(lists::play_buttons(&self.hub, &self.songs, p).pb(px(14.))))
    }
}

impl Render for SectionPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(window.viewport_size().width, cx);
        let body = lists::draw(&self.scroll, &self.hub, Self::line, window, cx);
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.hub, Some(self.section.name().into()), None, cx))
            .child(div().w_full().flex_1().min_h_0().child(body))
    }
}

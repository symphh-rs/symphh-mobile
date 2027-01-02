//! An album's page: its cover, whose it is, and its songs in order.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::Library;
use symphh_engine::words::plural;

use super::lists::{self, facts, length, secs_of};
use super::{Hub, Page};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, Lead, SIDE};

/// The page from top to bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Head,
    /// Where another disc begins.
    Disc(u32),
    Song(usize),
    End,
}

/// The lines for songs that are on these discs. Their numbers start over with
/// each disc, so from the second on it is said which one it is.
fn lines_for(discs: &[u32]) -> Vec<Line> {
    let mut lines = vec![Line::Head];
    for (n, disc) in discs.iter().enumerate() {
        if n > 0 && discs[n - 1] != *disc {
            lines.push(Line::Disc(*disc));
        }
        lines.push(Line::Song(n));
    }
    lines.push(Line::End);
    lines
}

/// Where the album is in the library. Names that differ only in capitals are
/// one album there, so they are here.
pub(super) fn find(library: &Library, artist: &str, title: &str) -> Option<usize> {
    let (artist, title) = (artist.to_lowercase(), title.to_lowercase());
    library.albums.iter().position(|album| album.title.to_lowercase() == title && album.artist.to_lowercase() == artist)
}

pub struct Album {
    hub: Hub,
    artist: String,
    title: String,
    scroll: lists::Lines,
    /// The state of the library that the rest was made from.
    rev: Option<u64>,
    place: Option<usize>,
    songs: Rc<Vec<usize>>,
    lines: Vec<Line>,
}

impl Album {
    pub fn new(hub: Hub, artist: String, title: String, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            hub,
            artist,
            title,
            scroll: lists::new_list(),
            rev: None,
            place: None,
            songs: Rc::default(),
            lines: Vec::new(),
        }
    }

    fn refresh(&mut self, cx: &App) {
        let session = self.hub.session.read(cx);
        if self.rev == Some(session.library_rev) {
            return;
        }
        self.rev = Some(session.library_rev);
        let library = &session.library;
        self.place = find(library, &self.artist, &self.title);
        self.songs = Rc::new(self.place.map(|place| library.albums[place].tracks.clone()).unwrap_or_default());
        let discs: Vec<u32> = self.songs.iter().map(|&song| library.tracks[song].disc).collect();
        self.lines = lines_for(&discs);
        lists::resize(&self.scroll, self.lines.len(), |n| match self.lines[n] {
            Line::Head => px(390.),
            Line::Disc(_) => px(48.),
            Line::Song(_) => lists::NUMBERED,
            Line::End => lists::END,
        });
    }

    fn line(&mut self, n: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.m3();
        match self.lines.get(n).copied().unwrap_or(Line::End) {
            Line::Head => self.draw_head(p, cx).into_any_element(),
            Line::Disc(disc) => parts::quiet(format!("Disc {disc}"), p)
                .w_full()
                .px(SIDE)
                .pt(px(16.))
                .pb(px(6.))
                .font_weight(FontWeight::MEDIUM)
                .into_any_element(),
            Line::Song(n) => div()
                .w_full()
                .child(lists::song(
                    ("song", n),
                    &self.songs,
                    n,
                    |track| Some(Lead::Number(track.number)),
                    |track| track.artist.clone(),
                    &self.hub,
                    cx,
                ))
                .into_any_element(),
            Line::End => div().h(lists::END).into_any_element(),
        }
    }

    fn draw_head(&self, p: Palette, cx: &App) -> Div {
        let library = &self.hub.session.read(cx).library;
        let Some(album) = self.place.and_then(|place| library.albums.get(place)) else { return div() };
        let year = album.year.map(|year| year.to_string()).unwrap_or_default();
        let said = facts([year, plural(self.songs.len(), "song"), length(secs_of(library, &self.songs))]);
        let (hub, artist) = (self.hub.clone(), album.artist.clone());
        let words = v_flex()
            .child(lists::head_name(album.title.clone(), 23.))
            .child(
                // As high as a finger needs, without taking that room from
                // the lines above and below it.
                div()
                    .id("artist")
                    .my(px(-8.))
                    .py(px(11.))
                    .truncate()
                    .text_size(px(15.5))
                    .line_height(relative(1.4))
                    .text_color(p.primary)
                    .active(|style| style.opacity(0.7))
                    .on_click(move |_, window, cx| hub.open(Page::Artist(artist.clone()), window, cx))
                    .child(album.artist.clone()),
            )
            .child(lists::small(said, p));
        v_flex()
            .w_full()
            .child(lists::head(parts::cover(album.cover.as_ref(), &album.title, lists::HEAD_PICTURE, px(18.)), words))
            .child(lists::play_buttons(&self.hub, &self.songs, p))
    }
}

impl Render for Album {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        let p = cx.m3();
        let more = self.place.map(|place| {
            let hub = self.hub.clone();
            lists::more_button(p, move |window, cx| lists::album_menu(&hub, place, window, cx))
        });
        let body = match self.place {
            Some(_) => lists::draw(&self.scroll, &self.hub, Self::line, window, cx),
            None => parts::empty(Lucide::Disc3, "This album is not here", "Its source may not be shown, or no longer have it.", p)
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
    use super::{Line, lines_for};

    #[test]
    fn a_second_disc_is_named() {
        use Line::{Disc, End, Head, Song};
        assert_eq!(lines_for(&[1, 1, 2]), [Head, Song(0), Song(1), Disc(2), Song(2), End]);
        assert_eq!(lines_for(&[1, 1]), [Head, Song(0), Song(1), End]);
        // Songs without a disc, before those with one.
        assert_eq!(lines_for(&[0, 1]), [Head, Song(0), Disc(1), Song(1), End]);
    }
}

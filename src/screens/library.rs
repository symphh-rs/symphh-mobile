//! The Library tab: every song, album and artist of the sources that are on.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::Library;
use symphh_engine::words::plural;

use super::lists::{self, GAP};
use super::{Hub, Sheet};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{AlbumSort, TrackSort};

/// The first two of what the switcher offers. The third is the artists.
const TRACKS: usize = 0;
const ALBUMS: usize = 1;

/// The orders each of the three can be in, with what they are called. The
/// first is the one it begins with.
const TRACK_SORTS: [(TrackSort, &str); 3] =
    [(TrackSort::Added, "Recently added"), (TrackSort::Title, "Title"), (TrackSort::Artist, "Artist")];
const ALBUM_SORTS: [(AlbumSort, &str); 3] =
    [(AlbumSort::Added, "Recently added"), (AlbumSort::Title, "Title"), (AlbumSort::Artist, "Artist")];
const ARTIST_SORTS: [&str; 2] = ["Name", "Recently added"];

/// One of the three lists: what is in it, and how far it is scrolled.
#[derive(Default)]
struct Shelf {
    /// Which of its orders it is in.
    sort: usize,
    /// The state of the library and the order that `places` was made from.
    made: Option<(u64, usize)>,
    places: Rc<Vec<usize>>,
    scroll: UniformListScrollHandle,
}

pub struct LibraryTab {
    hub: Hub,
    shown: usize,
    shelves: [Shelf; 3],
}

impl LibraryTab {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub, shown: ALBUMS, shelves: Default::default() }
    }

    fn refresh(&mut self, cx: &App) {
        let session = self.hub.session.read(cx);
        let shelf = &mut self.shelves[self.shown];
        let from = (session.library_rev, shelf.sort);
        if shelf.made == Some(from) {
            return;
        }
        shelf.made = Some(from);
        shelf.places = Rc::new(match self.shown {
            TRACKS => session.tracks_by(TRACK_SORTS[shelf.sort].0),
            ALBUMS => session.albums_by(ALBUM_SORTS[shelf.sort].0),
            _ => artists_by(&session.library, shelf.sort == 1),
        });
    }

    /// The names of the orders of what is shown.
    fn orders(&self) -> Vec<&'static str> {
        match self.shown {
            TRACKS => TRACK_SORTS.iter().map(|(_, name)| *name).collect(),
            ALBUMS => ALBUM_SORTS.iter().map(|(_, name)| *name).collect(),
            _ => ARTIST_SORTS.to_vec(),
        }
    }

    fn ask_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (shown, this, hub) = (self.shown, cx.entity().downgrade(), self.hub.clone());
        let sheet = Sheet::Pick {
            title: "Order".into(),
            options: Rc::new(self.orders().into_iter().map(SharedString::from).collect()),
            chosen: self.shelves[shown].sort,
            on_pick: Rc::new(move |sort, _, cx| {
                this.update(cx, |this, cx| {
                    let shelf = &mut this.shelves[shown];
                    if shelf.sort != sort {
                        shelf.sort = sort;
                        // Where it was scrolled to means nothing in another order.
                        shelf.scroll.0.borrow().base_handle.set_offset(Point::default());
                    }
                    cx.notify();
                })
                .ok();
                hub.close_sheet(cx);
            }),
        };
        self.hub.sheet(sheet, window, cx);
    }

    fn draw_head(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let shelf = &self.shelves[self.shown];
        let count = shelf.places.len();
        let count = plural(count, ["track", "album", "artist"][self.shown]);
        let order = self.orders().get(shelf.sort).copied().unwrap_or_default();
        let this = cx.entity().downgrade();
        v_flex()
            .w_full()
            .flex_none()
            .pt(px(6.))
            .child(
                h_flex()
                    .w_full()
                    .pl(SIDE)
                    .pr(px(8.))
                    .child(parts::headline("Library", 30.).flex_1())
                    .child(
                        parts::icon_button("order", Lucide::ArrowUpDown, p.on_surface_variant, p)
                            .on_click(cx.listener(|this, _, window, cx| this.ask_order(window, cx))),
                    ),
            )
            .child(div().w_full().px(SIDE).pt(px(8.)).child(parts::switcher(
                "library-shows",
                &["Tracks", "Albums", "Artists"],
                Some(self.shown),
                p,
                move |shown, _, cx| {
                    this.update(cx, |this, cx| {
                        this.shown = shown;
                        cx.notify();
                    })
                    .ok();
                },
            )))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .px(px(20.))
                    .pt(px(12.))
                    .pb(px(10.))
                    .line_height(relative(1.4))
                    .child(parts::quiet(count, p))
                    .child(parts::quiet(order, p)),
            )
    }

    fn draw_list(&self, window: &Window) -> UniformList {
        let (hub, places) = (self.hub.clone(), self.shelves[self.shown].places.clone());
        let list = match self.shown {
            TRACKS => uniform_list("tracks", places.len(), move |range: Range<usize>, _, cx| {
                range.map(|n| div().w_full().child(hub.song(("track", n), &places, n, None, cx))).collect::<Vec<_>>()
            }),
            ALBUMS => {
                let width = (window.viewport_size().width - SIDE * 2. - GAP) / 2.;
                uniform_list("albums", places.len().div_ceil(2), move |range: Range<usize>, _, cx| {
                    range.map(|row| draw_pair(&hub, &places, row, width, cx)).collect::<Vec<_>>()
                })
            }
            _ => uniform_list("artists", places.len(), move |range: Range<usize>, _, cx| {
                range
                    .map(|n| div().w_full().child(lists::artist_row(("artist", n), places[n], &hub, cx)))
                    .collect::<Vec<_>>()
            }),
        };
        list.track_scroll(&self.shelves[self.shown].scroll).size_full()
    }
}

/// Two albums side by side: a row of the grid.
fn draw_pair(hub: &Hub, places: &[usize], row: usize, width: Pixels, cx: &App) -> Div {
    let library = &hub.session.read(cx).library;
    let pair = (row * 2..places.len().min(row * 2 + 2)).filter_map(|n| {
        let (place, album) = (places[n], library.albums.get(places[n])?);
        Some(lists::album_tile(("album", n), album, place, album.artist.clone(), width, hub, cx))
    });
    // The room under a row is its own, since rows of such a list have none
    // between them.
    h_flex().w_full().h(lists::tile_height(width) + px(14.)).items_start().px(SIDE).gap(GAP).children(pair)
}

/// The artists, by name as the library has them, or whoever has something new
/// first.
fn artists_by(library: &Library, newest: bool) -> Vec<usize> {
    let mut all: Vec<usize> = (0..library.artists.len()).collect();
    if newest {
        let added = |artist: &usize| library.artists[*artist].albums.iter().map(|&album| library.albums[album].added).max();
        all.sort_by_cached_key(|artist| std::cmp::Reverse(added(artist)));
    }
    all
}

impl Render for LibraryTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        let p = cx.m3();
        let empty = self.shelves[self.shown].places.is_empty();
        v_flex().size_full().child(self.draw_head(p, cx)).child(div().w_full().flex_1().min_h_0().map(|body| {
            if empty {
                body.child(parts::empty(Lucide::Library, "Nothing here yet", "The songs of your sources show here once they were read.", p))
            } else {
                body.child(self.draw_list(window))
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::artists_by;
    use symphh_engine::library::{Library, Locator, Track};

    #[test]
    fn whoever_has_something_new_comes_first() {
        let track = |artist: &str, album: &str, added: i64| Track {
            source_id: "s".into(),
            locator: Locator::Subsonic(format!("{artist}{album}")),
            title: album.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            disc: 1,
            number: 1,
            secs: 60,
            added,
            cover: None,
            cover_id: None,
            bitrate: None,
            format: None,
            bit_depth: None,
            sample_rate: None,
            gain_track: None,
            gain_album: None,
            year: None,
        };
        let library = Library::build(vec![track("Aru", "a", 5), track("Bee", "b", 1), track("Bee", "c", 9), track("Cho", "d", 7)]);
        let names = |newest| -> Vec<&str> {
            artists_by(&library, newest).into_iter().map(|place| library.artists[place].name.as_str()).collect()
        };
        assert_eq!(names(false), ["Aru", "Bee", "Cho"]);
        assert_eq!(names(true), ["Bee", "Cho", "Aru"]);
    }
}

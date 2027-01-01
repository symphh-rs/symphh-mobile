//! The Library tab: every song, album and artist of the sources that are on.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::words::plural;

use super::lists::{self, GAP};
use super::{Hub, Orders, Sheet, Slide};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::AlbumsAs;
use crate::session::own::Own;
use crate::session::sorts::{self, AlbumSort, ArtistSort, TrackSort};

/// The first two of what the switcher offers. The third is the artists.
const TRACKS: usize = 0;
const ALBUMS: usize = 1;

/// What an order is called, its two directions, and what it is called turned
/// round.
type Said = (&'static str, [&'static str; 2], &'static str);

/// The orders each of the three can be in. The first is the one it begins with.
const TRACK_SORTS: [(TrackSort, Said); 7] = [
    (TrackSort::Added, ADDED),
    (TrackSort::Title, ("Title", LETTERS, "Title, Z to A")),
    (TrackSort::Artist, ("Artist", LETTERS, "Artist, Z to A")),
    (TrackSort::Album, ("Album", LETTERS, "Album, Z to A")),
    (TrackSort::Year, YEAR),
    (TrackSort::Length, ("Length", ["Longest first", "Shortest first"], "Length, shortest first")),
    (TrackSort::Played, ("Most played", ["Most first", "Fewest first"], "Least played")),
];
const ALBUM_SORTS: [(AlbumSort, Said); 5] = [
    (AlbumSort::Added, ADDED),
    (AlbumSort::Title, ("Title", LETTERS, "Title, Z to A")),
    (AlbumSort::Artist, ("Artist", LETTERS, "Artist, Z to A")),
    (AlbumSort::Year, YEAR),
    (AlbumSort::Songs, SONGS),
];
const ARTIST_SORTS: [(ArtistSort, Said); 3] =
    [(ArtistSort::Name, ("Name", LETTERS, "Name, Z to A")), (ArtistSort::Added, ADDED), (ArtistSort::Songs, SONGS)];

const DATES: [&str; 2] = ["Newest first", "Oldest first"];
const LETTERS: [&str; 2] = ["A to Z", "Z to A"];
const ADDED: Said = ("Recently added", DATES, "First added");
const YEAR: Said = ("Year", DATES, "Year, oldest first");
const SONGS: Said = ("Number of songs", ["Most first", "Fewest first"], "Fewest songs");

/// The place of an order among those a list has.
fn place_of<S: PartialEq>(sorts: &[(S, Said)], sort: S) -> usize {
    sorts.iter().position(|(one, _)| *one == sort).unwrap_or(0)
}

/// The order that is set for one of the three, and whether it is turned round.
fn order_of(shown: usize, own: &Own) -> (usize, bool) {
    match shown {
        TRACKS => (place_of(&TRACK_SORTS, own.track_sort), own.track_sort_back),
        ALBUMS => (place_of(&ALBUM_SORTS, own.album_sort), own.album_sort_back),
        _ => (place_of(&ARTIST_SORTS, own.artist_sort), own.artist_sort_back),
    }
}

fn set_order(shown: usize, (order, back): (usize, bool), own: &mut Own) {
    match shown {
        TRACKS => (own.track_sort, own.track_sort_back) = (TRACK_SORTS[order].0, back),
        ALBUMS => (own.album_sort, own.album_sort_back) = (ALBUM_SORTS[order].0, back),
        _ => (own.artist_sort, own.artist_sort_back) = (ARTIST_SORTS[order].0, back),
    }
}

/// What the orders of one of the three are called.
fn orders(shown: usize) -> Vec<Said> {
    match shown {
        TRACKS => TRACK_SORTS.iter().map(|(_, said)| *said).collect(),
        ALBUMS => ALBUM_SORTS.iter().map(|(_, said)| *said).collect(),
        _ => ARTIST_SORTS.iter().map(|(_, said)| *said).collect(),
    }
}

/// How high the heading is: the title, the switcher, and the line that counts.
const HEAD: Pixels = px(144.);
/// Play and Shuffle under them, for the tracks.
const BUTTONS: Pixels = px(54.);
/// It reaches this far over the page's edge, where it is cut off. On many
/// phones the edge falls between two pixels, and a line of the list would show
/// over a heading that ends there too.
const OVER: Pixels = px(4.);

/// The heading, which moves out of the way of the list. It goes up with the
/// list, comes back as soon as the list is moved down again, and does not
/// stop half way.
struct Heading {
    /// How much of it is out of sight, 0..=1.
    gone: Slide,
    /// Which way the list goes, and how far it went that way.
    leaving: bool,
    run: f32,
    settling: Option<Task<()>>,
}

impl Heading {
    fn shown() -> Self {
        Self { gone: Slide::resting(0.), leaving: false, run: 0., settling: None }
    }

    /// The list was moved by this many pixels, up being less than 0, and the
    /// heading is this high.
    fn moved(&mut self, by: f32, height: Pixels) {
        self.run = if self.run * by < 0. { by } else { self.run + by };
        // A finger trembles a little.
        if self.run.abs() > 6. {
            self.leaving = self.run < 0.;
        }
        self.gone = Slide::resting((self.gone.at - by / f32::from(height)).clamp(0., 1.));
    }

    fn settle(&mut self) {
        self.gone.go(if self.leaving { 1. } else { 0. });
    }
}

/// One of the three lists: what is in it, and how far it is scrolled.
struct Shelf {
    made: Option<Made>,
    places: Rc<Vec<usize>>,
    scroll: lists::Lines,
}

/// What `Shelf::places` was made from.
#[derive(Clone, Copy, PartialEq)]
struct Made {
    library: u64,
    /// The state of the history, for an order that hangs on it.
    history: Option<u64>,
    order: (usize, bool),
    /// How many are beside each other.
    across: usize,
}

impl Shelf {
    fn new() -> Self {
        Self { made: None, places: Rc::default(), scroll: lists::new_list() }
    }
}

pub struct LibraryTab {
    hub: Hub,
    shown: usize,
    shelves: [Shelf; 3],
    heading: Heading,
}

impl LibraryTab {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub, shown: ALBUMS, shelves: std::array::from_fn(|_| Shelf::new()), heading: Heading::shown() }
    }

    /// How high the heading is over what is shown.
    fn head(&self) -> Pixels {
        head(self.shown, self.shelves[self.shown].places.len())
    }

    fn refresh(&mut self, width: Pixels, cx: &App) {
        let session = self.hub.session.read(cx);
        let shelf = &mut self.shelves[self.shown];
        let across = if self.shown == ALBUMS { across(session.own.albums_as) } else { 1 };
        let (library, own) = (&session.library, &session.own);
        let by_plays = self.shown == TRACKS && own.track_sort == TrackSort::Played;
        let from = Made {
            library: session.library_rev,
            history: by_plays.then_some(session.history_rev),
            order: order_of(self.shown, own),
            across,
        };
        if shelf.made == Some(from) {
            return;
        }
        if shelf.made.replace(from).is_some_and(|was| was.order != from.order) {
            // Where it was scrolled to means nothing in another order.
            shelf.scroll.scroll_to(ListOffset::default());
            self.heading = Heading::shown();
        }
        shelf.places = Rc::new(match self.shown {
            TRACKS => sorts::tracks(library, session.history(), own.track_sort, own.track_sort_back),
            ALBUMS => sorts::albums(library, own.album_sort, own.album_sort_back),
            _ => sorts::artists(library, own.artist_sort, own.artist_sort_back),
        });
        let lines = shelf.places.len().div_ceil(across);
        // The first line is the room the heading takes.
        let (first, line) = (head(self.shown, shelf.places.len()), if across > 1 { row_of(width, across) } else { parts::row_height() });
        lists::resize(&shelf.scroll, 1 + lines, |n| if n == 0 { first } else { line });
    }

    fn ask_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (shown, session) = (self.shown, self.hub.session.clone());
        let (chosen, back) = order_of(shown, &session.read(cx).own);
        let orders = orders(shown);
        let sheet = Sheet::Order(Orders {
            names: Rc::new(orders.iter().map(|(name, ..)| *name).collect()),
            chosen,
            ways: orders[chosen].1,
            back,
            on_pick: Rc::new(move |order, back, _, cx| {
                session.update(cx, |session, cx| session.change_own(|own| set_order(shown, (order, back), own), cx));
            }),
        });
        self.hub.sheet(sheet, window, cx);
    }

    fn draw_head(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let shelf = &self.shelves[self.shown];
        let count = shelf.places.len();
        let count = plural(count, ["track", "album", "artist"][self.shown]);
        let (order, back) = order_of(self.shown, &self.hub.session.read(cx).own);
        let (name, _, turned) = orders(self.shown)[order];
        let this = cx.entity().downgrade();
        v_flex()
            .w_full()
            .h(self.head() + OVER)
            .pt(OVER + px(6.))
            .bg(p.surface)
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
                        this.heading = Heading::shown();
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
                    .child(parts::quiet(if back { turned } else { name }, p)),
            )
            .when(self.head() > HEAD, |head| head.child(lists::play_buttons(&self.hub, &shelf.places, p).pt(px(2.))))
    }

    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let by = f32::from(event.delta.pixel_delta(px(20.)).y);
        if by == 0. {
            return;
        }
        self.heading.moved(by, self.head());
        self.heading.settling = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            this.update(cx, |this, cx| {
                this.heading.settle();
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(n) = n.checked_sub(1) else { return div().h(self.head()).into_any_element() };
        let places = &self.shelves[self.shown].places;
        match self.shown {
            TRACKS => div().w_full().child(self.hub.song(("track", n), places, n, None, cx)).into_any_element(),
            ALBUMS => match across(self.hub.session.read(cx).own.albums_as) {
                1 => match places.get(n) {
                    Some(&place) => div().w_full().child(lists::album_row(("album", n), place, &self.hub, cx)).into_any_element(),
                    None => div().into_any_element(),
                },
                across => draw_albums(&self.hub, places, n, across, window.viewport_size().width, cx).into_any_element(),
            },
            _ => match places.get(n) {
                Some(&place) => div().w_full().child(lists::artist_row(("artist", n), place, &self.hub, cx)).into_any_element(),
                None => div().into_any_element(),
            },
        }
    }
}

/// How high the heading is over so many of what is shown.
fn head(shown: usize, count: usize) -> Pixels {
    if shown == TRACKS && count > 0 { HEAD + BUTTONS } else { HEAD }
}

/// How many albums stand beside each other.
pub(super) fn across(albums: AlbumsAs) -> usize {
    match albums {
        AlbumsAs::Two => 2,
        AlbumsAs::Three => 3,
        AlbumsAs::List => 1,
    }
}

/// How wide each of them is on a page this wide.
fn width_of(page: Pixels, across: usize) -> Pixels {
    (page - SIDE * 2. - GAP * (across - 1) as f32) / across as f32
}

/// How high a row of the grid is, with the room under it. That is its own,
/// since rows of such a list have none between them.
pub(super) fn row_of(page: Pixels, across: usize) -> Pixels {
    lists::tile_height(width_of(page, across)) + px(14.)
}

/// Albums side by side: a row of the grid.
pub(super) fn draw_albums(hub: &Hub, places: &[usize], row: usize, across: usize, page: Pixels, cx: &App) -> Div {
    let library = &hub.session.read(cx).library;
    let width = width_of(page, across);
    let some = (row * across..places.len().min((row + 1) * across)).filter_map(|n| {
        let (place, album) = (places[n], library.albums.get(places[n])?);
        Some(lists::album_tile(("album", n), album, place, album.artist.clone(), width, hub, cx))
    });
    h_flex().w_full().h(row_of(page, across)).items_start().px(SIDE).gap(GAP).children(some)
}

impl Render for LibraryTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(window.viewport_size().width, cx);
        let (p, height) = (cx.m3(), self.head());
        let shelf = &self.shelves[self.shown];
        if shelf.places.is_empty() {
            return v_flex()
                .size_full()
                .child(self.draw_head(p, cx).mt(-OVER))
                .child(parts::empty(Lucide::Library, "Nothing here yet", "The music of your sources shows here.", p))
                .into_any_element();
        }
        if self.heading.gone.step() {
            window.request_animation_frame();
        }
        // Near its beginning the list still has the heading's room in sight,
        // and the heading goes no faster than that.
        let top = shelf.scroll.logical_scroll_top();
        let room = if top.item_ix > 0 { 1. } else { f32::from(top.offset_in_item) / f32::from(height) };
        let gone = self.heading.gone.at.min(room);
        let list = lists::draw_below(height * (1. - gone), &shelf.scroll, &self.hub, Self::line, window, cx);
        div()
            .id("library")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_scroll(cx.listener(Self::scrolled))
            // Each of the three has a scroll bar of its own.
            .child(div().id(("shelf", self.shown)).size_full().child(list))
            .when(gone < 1., |page| {
                page.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(-height * gone - OVER)
                        .w_full()
                        // Taps stay with it, and the list can be moved by it.
                        .block_mouse_except_scroll()
                        .child(self.draw_head(p, cx)),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{ALBUMS, BUTTONS, HEAD, Heading, Own, TRACKS, head, order_of, orders, set_order};

    #[test]
    fn the_heading_leaves_with_the_list_and_comes_back_at_once() {
        let mut heading = Heading::shown();
        for _ in 0..5 {
            heading.moved(-40., HEAD + BUTTONS);
        }
        assert_eq!(heading.gone.at, 1.);
        // A tremble as the finger lifts does not bring it back,
        heading.moved(2., HEAD + BUTTONS);
        heading.settle();
        assert_eq!(heading.gone.to, 1.);
        // and a short move the other way brings back all of it.
        heading.moved(20., HEAD + BUTTONS);
        heading.settle();
        assert_eq!(heading.gone.to, 0.);
    }

    #[test]
    fn only_tracks_have_buttons_to_play_them_all() {
        assert_eq!([head(TRACKS, 707), head(TRACKS, 0), head(ALBUMS, 601)], [HEAD + BUTTONS, HEAD, HEAD]);
    }

    #[test]
    fn every_order_is_set_and_found_again() {
        for shown in 0..3 {
            let mut own = Own::default();
            assert_eq!(order_of(shown, &own), (0, false), "the first is the one it begins with");
            for order in 0..orders(shown).len() {
                for back in [true, false] {
                    set_order(shown, (order, back), &mut own);
                    assert_eq!(order_of(shown, &own), (order, back));
                }
            }
            set_order(shown, (0, false), &mut own);
            assert_eq!(own, Own::default(), "and touches nothing else");
        }
    }
}

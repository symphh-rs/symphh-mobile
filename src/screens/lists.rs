//! What the browsing screens share: the lines of facts under a name, albums
//! in a row and in a grid, people, and the head of a page that is about a
//! number of songs.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::{Album, Library, Track, hue_of};
use symphh_engine::words::plural;

use super::{Hub, Page, Sheet, row_swipe};
use crate::look::material::{Material as _, Palette, art};
use crate::look::parts::{self, Lead, SIDE};
use crate::look::scrollbar::{self, ScrollBar, Scrolls};
use crate::session::Session;

/// How wide an album is in a row of them.
pub const TILE: Pixels = px(146.);
/// The room between two albums, in a row and in a grid.
pub const GAP: Pixels = px(12.);
/// The height of a song's row with its number in place of a cover.
pub const NUMBERED: Pixels = px(52.);
/// The room under the last line of a page.
pub const END: Pixels = px(14.);

// ---- Words --------------------------------------------------------------

/// What stands between two facts on one line.
pub const BETWEEN: &str = " / ";

/// Facts on one line. Empty ones are left out.
pub fn facts(of: impl IntoIterator<Item = String>) -> String {
    of.into_iter().filter(|fact| !fact.is_empty()).collect::<Vec<_>>().join(BETWEEN)
}

/// How long songs take together, to the minute: "7 h 34 min". Empty when no
/// length is known.
pub fn length(secs: u32) -> String {
    if secs == 0 {
        return String::new();
    }
    // Never "0 min" for a few seconds of music.
    let minutes = ((secs + 30) / 60).max(1);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

pub fn secs_of(library: &Library, songs: &[usize]) -> u32 {
    songs.iter().filter_map(|&song| library.tracks.get(song)).map(|track| track.secs).sum()
}

// ---- Lists --------------------------------------------------------------

/// A list that draws only what can be seen, for a page whose head scrolls
/// along with its rows. It measures a line when that comes to be seen, and
/// goes by about how high it is until then. Without that its scroll bar would
/// know nothing of the lines further down.
#[derive(Clone)]
pub struct Lines {
    state: ListState,
    /// So many lines about so high, from the first one on.
    about: Rc<RefCell<Vec<(usize, Pixels)>>>,
    /// How wide the list was when it was told. Whenever that changes, and when
    /// it is first laid out, it forgets every height.
    told: Rc<Cell<Option<Pixels>>>,
    /// There are buttons at its right edge, which the scroll bar leaves room.
    buttons: bool,
}

impl std::ops::Deref for Lines {
    type Target = ListState;

    fn deref(&self) -> &ListState {
        &self.state
    }
}

impl Lines {
    pub fn with_buttons(mut self) -> Self {
        self.buttons = true;
        self
    }

    /// Tell the list about its lines, and leave it scrolled to where it is.
    fn tell(&self) {
        let top = self.logical_scroll_top();
        self.splice(0..self.item_count(), 0);
        for &(count, high) in self.about.borrow().iter() {
            let from = self.item_count();
            self.splice(from..from, count);
            // Goes to those that have no height yet.
            let _ = self.state.clone().with_uniform_item_height(high);
        }
        self.scroll_to(top);
        // The line at the top may have become a lower one.
        self.remeasure_items(0..self.item_count());
    }

    /// To lay after the list. It draws nothing.
    fn keeps_told(&self) -> impl IntoElement {
        let list = self.clone();
        let tell = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
            if list.told.replace(Some(bounds.size.width)) != Some(bounds.size.width) {
                list.tell();
            }
        };
        canvas(tell, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
    }
}

pub fn new_list() -> Lines {
    Lines { state: ListState::new(0, ListAlignment::Top, px(240.)), about: Rc::default(), told: Rc::default(), buttons: false }
}

/// The list of a page, going on behind the small player and ending clear of
/// it, with its scroll bar. `line` draws the nth one.
pub fn draw<V: Render>(
    list: &Lines,
    hub: &Hub,
    line: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) -> AnyElement + 'static,
    window: &Window,
    cx: &mut Context<V>,
) -> AnyElement {
    draw_below(px(0.), list, hub, line, window, cx)
}

/// The same with this much of its top covered.
pub fn draw_below<V: Render>(
    covered: Pixels,
    list: &Lines,
    hub: &Hub,
    line: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) -> AnyElement + 'static,
    window: &Window,
    cx: &mut Context<V>,
) -> AnyElement {
    let room = hub.room_for_player(window, cx);
    div()
        .relative()
        .size_full()
        .child(end_glides(&list.state))
        .child(gpui_kit::list(list.state.clone(), cx.processor(line)).size_full().pb(room))
        .child(list.keeps_told())
        .child(scrollbar::bar(Scrolls::List(list.state.clone()), room).below(covered).when(list.buttons, ScrollBar::beside))
        .into_any_element()
}

/// Draws nothing. After a flick GPUI goes on scrolling a list that is at its
/// end already, for seconds, and takes the next tap for a finger that stops
/// it. So that tap would do nothing, with nothing seen to move. Here such a
/// glide is stopped when it gets the list no further.
fn end_glides(list: &ListState) -> impl IntoElement {
    let list = list.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let mut before = None;
            // Painted before the list, this hears of a scroll first on the way
            // in and last on the way out, when the list has moved.
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if event.touch_phase != TouchPhase::Moved || !hitbox.should_handle_scroll(window) {
                    return;
                }
                let top = list.logical_scroll_top();
                let at = (top.item_ix, top.offset_in_item);
                if phase == DispatchPhase::Capture {
                    before = Some(at);
                } else if before.take() == Some(at) && event.delta.pixel_delta(px(20.)).y != px(0.) {
                    let position = event.position;
                    window.defer(cx, move |window, cx| stop_gliding(position, window, cx));
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A finger that comes and is gone again stops a glide, and is no tap. While
/// another finger is on the screen it counts for nothing.
pub(super) fn stop_gliding(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    for phase in [TouchPhase::Started, TouchPhase::Cancelled] {
        let touch = TouchEvent { id: TouchId(u64::MAX), phase, position, ..Default::default() };
        window.dispatch_event(PlatformInput::Touch(touch), cx);
    }
}

/// Give a list other lines, and leave it scrolled to where it is. `high` says
/// about how high the nth one is.
pub fn resize(list: &Lines, lines: usize, high: impl Fn(usize) -> Pixels) {
    let mut about: Vec<(usize, Pixels)> = Vec::new();
    for height in (0..lines).map(high) {
        match about.last_mut() {
            Some((count, same)) if *same == height => *count += 1,
            _ => about.push((1, height)),
        }
    }
    *list.about.borrow_mut() = about;
    list.tell();
}

/// The tiles of a row that can be seen, with one more on either side, when it
/// was scrolled so far on a screen this wide.
fn in_sight(scrolled: f32, width: f32, count: usize) -> Range<usize> {
    let step = f32::from(TILE + GAP);
    let from = scrolled - f32::from(SIDE);
    let first = (from / step).floor().max(1.) as usize - 1;
    let last = ((from + width) / step).ceil().max(0.) as usize + 1;
    first.min(count)..last.min(count)
}

/// Albums in a row that a finger moves sideways. Only those in sight are
/// drawn: a search can find hundreds. `under` says the second line of each.
pub fn album_strip(
    id: &'static str,
    places: &[usize],
    scroll: &ScrollHandle,
    hub: &Hub,
    under: impl Fn(&Album) -> String,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let seen = in_sight(-f32::from(scroll.offset().x), f32::from(window.viewport_size().width), places.len());
    let step = TILE + GAP;
    let (before, after) = (step * seen.start as f32, step * (places.len() - seen.end) as f32);
    let library = &hub.session.read(cx).library;
    let tiles = seen.filter_map(|n| {
        let (place, album) = (places[n], library.albums.get(places[n])?);
        Some(album_tile((id, n), album, place, under(album), TILE, hub, cx).mr(GAP))
    });
    h_flex()
        .id(id)
        .w_full()
        .items_start()
        .overflow_x_scroll()
        // Or a finger moving up the page would move the row sideways.
        .restrict_scroll_to_axis()
        .track_scroll(scroll)
        .child(div().flex_none().w(SIDE + before).h(px(1.)))
        .children(tiles)
        .child(div().flex_none().w(after + SIDE - GAP).h(px(1.)))
        .into_any_element()
}

/// An album as its cover with two lines under it. A tap opens its page, a
/// long press its menu.
pub fn album_tile(
    id: impl Into<ElementId>,
    album: &Album,
    place: usize,
    under: String,
    width: Pixels,
    hub: &Hub,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.m3();
    let page = Page::Album { artist: album.artist.clone(), title: album.title.clone() };
    let (open, menu) = (hub.clone(), hub.clone());
    v_flex()
        .id(id)
        .flex_none()
        .w(width)
        .active(|style| style.opacity(0.75))
        .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
        .map(|tile| parts::long_press(tile, move |window, cx| album_menu(&menu, place, window, cx)))
        .child(
            div()
                .relative()
                .flex_none()
                .size(width)
                .child(parts::cover(album.cover.as_ref(), &album.title, width, px(16.)))
                .child(play_over(is_on(hub.session.read(cx), album), album.tracks.clone(), hub, p)),
        )
        .child(
            div()
                .mt(px(7.))
                .truncate()
                .text_size(px(14.))
                .line_height(relative(1.4))
                .font_weight(FontWeight::MEDIUM)
                .child(album.title.clone()),
        )
        .child(small(under, p))
}

/// Whether the playing song is of this album, and whether it sounds.
pub fn is_on(session: &Session, album: &Album) -> Option<bool> {
    let song = session.current()?;
    let is_it = |&place: &usize| session.library.tracks.get(place).is_some_and(|track| session.is_current(track));
    (song.album == album.title && album.tracks.iter().any(is_it)).then(|| session.is_going())
}

/// The button in the corner of a cover that plays what the cover is of. Where
/// that is on already, it stops it and has it go on.
pub fn play_over(on: Option<bool>, songs: Vec<usize>, hub: &Hub, p: Palette) -> Stateful<Div> {
    let hub = hub.clone();
    let icon = if on == Some(true) { Lucide::Pause } else { Lucide::Play };
    // On a light page the theme's colour is dark, as the button is.
    let colour = if p.surface.l > 0.5 { white() } else { p.primary };
    // A finger gets a little more than what is seen.
    div()
        .id("play-over")
        .absolute()
        .left_0()
        .bottom_0()
        .size(px(50.))
        .flex()
        .items_center()
        .justify_center()
        .active(|button| button.opacity(0.6))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            hub.session.update(cx, |session, cx| match on {
                Some(_) => session.toggle(cx),
                None => session.play(songs.clone(), 0, cx),
            });
        })
        .child(
            div()
                .size(px(36.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(black().opacity(0.62))
                .child(parts::icon(icon, 18., colour)),
        )
}

/// How high an album is with its two lines.
pub fn tile_height(width: Pixels) -> Pixels {
    width + px(7.) + px(14. * 1.4) + px(12.5 * 1.4)
}

/// The smaller text under a name, on one line.
pub fn small(text: impl Into<SharedString>, p: Palette) -> Div {
    div().truncate().text_size(px(12.5)).line_height(relative(1.4)).text_color(p.on_surface_variant).child(text.into())
}

/// An album as a row, for a list of them.
pub fn album_row(id: impl Into<ElementId>, place: usize, hub: &Hub, cx: &App) -> AnyElement {
    let p = cx.m3();
    let library = &hub.session.read(cx).library;
    let Some(album) = library.albums.get(place) else { return div().h(parts::row_height()).into_any_element() };
    let page = Page::Album { artist: album.artist.clone(), title: album.title.clone() };
    let year = album.year.map(|year| year.to_string()).unwrap_or_default();
    let (open, menu) = (hub.clone(), hub.clone());
    parts::row(id, false, p)
        .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
        .map(|row| parts::long_press(row, move |window, cx| album_menu(&menu, place, window, cx)))
        .child(parts::cover(album.cover.as_ref(), &album.title, parts::row_picture(), px(9.)))
        .child(parts::two_lines(album.title.clone(), facts([album.artist.clone(), year]), p.on_surface, p))
        .child(parts::quiet(plural(album.tracks.len(), "track"), p).flex_none().text_size(px(12.5)))
        .into_any_element()
}

/// An artist as a row: a round picture, and how much there is of them.
pub fn artist_row(id: impl Into<ElementId>, place: usize, hub: &Hub, cx: &App) -> AnyElement {
    let p = cx.m3();
    let library = &hub.session.read(cx).library;
    let Some(artist) = library.artists.get(place) else { return div().h(parts::row_height()).into_any_element() };
    let songs = artist.albums.iter().filter_map(|&album| library.albums.get(album)).map(|album| album.tracks.len()).sum();
    let under = facts([plural(artist.albums.len(), "album"), plural(songs, "track")]);
    let (open, menu, name) = (hub.clone(), hub.clone(), artist.name.clone());
    parts::row(id, false, p)
        .on_click(move |_, window, cx| open.open(Page::Artist(name.clone()), window, cx))
        .map(|row| parts::long_press(row, move |window, cx| artist_menu(&menu, place, window, cx)))
        .child(artist_picture(library, place, parts::row_picture()))
        .child(parts::two_lines(artist.name.clone(), under, p.on_surface, p))
        .into_any_element()
}

/// An artist's picture. Most sources have none; then it is the cover of their
/// newest album, the one their page shows first.
pub fn artist_picture(library: &Library, place: usize, size: Pixels) -> AnyElement {
    let Some(artist) = library.artists.get(place) else { return div().size(size).into_any_element() };
    let cover = || {
        let albums = artist.albums.iter().filter_map(|&album| library.albums.get(album));
        albums.filter(|album| album.cover.is_some()).min_by_key(|album| std::cmp::Reverse(album.year))?.cover.as_ref()
    };
    parts::cover(artist.picture.as_ref().or_else(cover), &artist.name, size, size / 2.)
}

/// `Hub::song`, for a song whose second line is not its artist, or whose
/// number stands before it.
pub fn song(
    id: impl Into<ElementId>,
    list: &Rc<Vec<usize>>,
    n: usize,
    lead: impl FnOnce(&Track) -> Option<Lead>,
    under: impl FnOnce(&Track) -> String,
    hub: &Hub,
    cx: &App,
) -> AnyElement {
    let session = hub.session.read(cx);
    let Some((place, track)) = list.get(n).and_then(|&place| Some((place, session.library.tracks.get(place)?))) else {
        return div().h(parts::row_height()).into_any_element();
    };
    let lead = lead(track).unwrap_or_else(|| Lead::Cover(session.library.cover_of(place).cloned()));
    let numbered = matches!(lead, Lead::Number(_));
    let (player, list, menu) = (hub.clone(), list.clone(), hub.clone());
    let (pressed, id) = (Box::new(track.clone()), id.into());
    let row = parts::song_row(id.clone(), track, lead, under(track), session.is_current(track), cx.m3())
        .when(numbered, |row| row.h(NUMBERED))
        .on_click(move |_, window, cx| {
            player.tapped_song(&list, n, window, cx);
        })
        .map(|row| {
            parts::long_press(row, move |window, cx| {
                menu.sheet(Sheet::Song { track: pressed.clone(), queued: None, listed: None }, window, cx);
            })
        });
    row_swipe::swiped(hub, id, track, row, cx)
}

// ---- Menus --------------------------------------------------------------

/// Bring up what can be done with these songs together.
fn songs_menu(hub: &Hub, title: String, under: String, songs: &[usize], own: Option<String>, window: &mut Window, cx: &mut App) {
    let library = &hub.session.read(cx).library;
    let songs = songs.iter().filter_map(|&song| library.tracks.get(song)).map(Track::key).collect();
    hub.sheet(Sheet::Songs { title: title.into(), under: under.into(), songs: Rc::new(songs), own }, window, cx);
}

/// The same for the playlist of a page. One of your own has something to do
/// also where no songs are in it.
pub fn playlist_menu(hub: &Hub, page: &Page, name: String, songs: &[usize], window: &mut Window, cx: &mut App) {
    let own = page.own_playlist().map(String::from);
    if !songs.is_empty() || own.is_some() {
        let kept = own.as_ref().and_then(|id| Some(hub.session.read(cx).playlist(id)?.tracks.len()));
        let under = counted(kept.unwrap_or(songs.len()), songs.len());
        songs_menu(hub, name, under, songs, own, window, cx);
    }
}

/// How many songs a playlist keeps, which is what goes when it is deleted, and
/// how many of them can be found now where that is not all.
fn counted(kept: usize, here: usize) -> String {
    let rest = match here {
        0 if kept > 0 => "none here now".into(),
        _ if here < kept => format!("{here} here now"),
        _ => String::new(),
    };
    facts([plural(kept, "song"), rest])
}

pub fn album_menu(hub: &Hub, place: usize, window: &mut Window, cx: &mut App) {
    let Some(album) = hub.session.read(cx).library.albums.get(place).cloned() else { return };
    songs_menu(hub, album.title, album.artist, &album.tracks, None, window, cx);
}

pub fn artist_menu(hub: &Hub, place: usize, window: &mut Window, cx: &mut App) {
    let library = &hub.session.read(cx).library;
    let Some(artist) = library.artists.get(place) else { return };
    let songs = symphh_engine::artist::songs(library, &symphh_engine::artist::albums_newest_first(library, artist));
    let under = facts([plural(artist.albums.len(), "album"), plural(songs.len(), "track")]);
    songs_menu(hub, artist.name.clone(), under, &songs, None, window, cx);
}

// ---- The head of a page -------------------------------------------------

/// The picture at the head of an album's or a playlist's page.
pub const HEAD_PICTURE: Pixels = px(132.);

/// The picture beside the name and what is said of it.
pub fn head(picture: AnyElement, words: Div) -> Div {
    h_flex().w_full().px(SIDE).pt(px(6.)).gap(px(14.)).items_end().child(picture).child(words.flex_1().min_w_0())
}

/// The name in a head. A long one goes over several lines.
pub fn head_name(name: impl Into<SharedString>, size: f32) -> Div {
    parts::headline(name, size).line_height(relative(1.15)).line_clamp(4).text_ellipsis()
}

/// Play and Shuffle, for all songs of the page.
pub fn play_buttons(hub: &Hub, songs: &Rc<Vec<usize>>, p: Palette) -> Div {
    let (play, all) = (hub.clone(), songs.clone());
    let (mix, any) = (hub.clone(), songs.clone());
    h_flex()
        .w_full()
        .px(SIDE)
        .pt(px(14.))
        .pb(px(8.))
        .gap(px(10.))
        .child(parts::pill("play", Some(Lucide::Play), "Play", true, p).on_click(move |_, _, cx| {
            play.session.update(cx, |session, cx| session.play(all.to_vec(), 0, cx));
        }))
        .child(parts::pill("shuffle", Some(Lucide::Shuffle), "Shuffle", false, p).on_click(move |_, _, cx| {
            mix.session.update(cx, |session, cx| session.play_mixed(any.to_vec(), cx));
        }))
}

/// The three dots at the top of a page.
pub fn more_button(p: Palette, on_click: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    parts::icon_button("more", Lucide::EllipsisVertical, p.on_surface, p)
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}

// ---- The picture of a playlist ------------------------------------------

/// The songs whose covers make up the picture of a list: the first of each
/// of its first four albums.
pub fn faces(library: &Library, songs: &[usize]) -> Vec<usize> {
    let mut faces: Vec<usize> = Vec::with_capacity(4);
    for &song in songs {
        let Some(album) = library.album_of.get(song) else { continue };
        if faces.iter().all(|&face| library.album_of.get(face) != Some(album)) {
            faces.push(song);
            if faces.len() == 4 {
                break;
            }
        }
    }
    faces
}

/// Four covers in one picture. With fewer albums than that it is the first
/// one's cover, and with none a sign for a list.
pub fn collage(library: &Library, faces: &[usize], size: Pixels, radius: Pixels, p: Palette) -> AnyElement {
    let face = |song: usize| Some((library.tracks.get(song)?, library.cover_of(song)));
    let faces: Vec<_> = faces.iter().filter_map(|&song| face(song)).collect();
    match faces.as_slice() {
        [] => sign(Lucide::ListMusic, size, radius, p.surface_container_highest, p.primary),
        four if four.len() == 4 => {
            let half = size / 2.;
            let quarters = four.iter().enumerate().map(|(n, (track, cover))| {
                // The rounding is each quarter's own: a round frame would not
                // cut them.
                let round = move |part: Div| match n {
                    0 => part.rounded_tl(radius),
                    1 => part.rounded_tr(radius),
                    2 => part.rounded_bl(radius),
                    _ => part.rounded_br(radius),
                };
                let hue = hue_of(&track.album);
                let blank = move || round(art(hue, half, px(0.))).into_any_element();
                let Some(cover) = cover else { return blank() };
                let picture = img(cover.to_path_buf()).flex_none().size(half).object_fit(ObjectFit::Cover);
                match n {
                    0 => picture.rounded_tl(radius),
                    1 => picture.rounded_tr(radius),
                    2 => picture.rounded_bl(radius),
                    _ => picture.rounded_br(radius),
                }
                .with_loading(blank)
                .with_fallback(blank)
                .into_any_element()
            });
            div().flex().flex_wrap().flex_none().size(size).children(quarters).into_any_element()
        }
        [(track, cover), ..] => parts::cover(*cover, &track.album, size, radius),
    }
}

/// An icon on a square, where there is no cover.
pub fn sign(name: Lucide, size: Pixels, radius: Pixels, back: Hsla, front: Hsla) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .rounded(radius)
        .bg(back)
        .child(parts::icon(name, (f32::from(size) * 0.36).max(22.), front))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{counted, facts, faces, in_sight, length, new_list, resize};
    use gpui_kit::{ListOffset, px};
    use symphh_engine::library::{Library, Locator, Track};

    #[test]
    fn a_playlist_says_how_many_songs_it_keeps() {
        assert_eq!([counted(0, 0), counted(1, 1), counted(12, 12)], ["0 songs", "1 song", "12 songs"]);
        assert_eq!(counted(12, 3), "12 songs / 3 here now", "the others are from a source that is off");
        assert_eq!(counted(1, 0), "1 song / none here now");
    }

    #[test]
    fn a_list_stays_where_it_is_when_its_lines_change() {
        let list = new_list();
        let high = |n| if n == 0 { px(200.) } else { px(60.) };
        resize(&list, 700, high);
        assert_eq!(*list.about.borrow(), [(1, px(200.)), (699, px(60.))]);
        // All of it counts for the scroll bar, though none was seen yet.
        assert_eq!(list.max_offset_for_scrollbar().y, px(200. + 699. * 60.));
        list.scroll_to(ListOffset { item_ix: 300, offset_in_item: px(12.) });
        resize(&list, 650, high);
        let top = list.logical_scroll_top();
        assert_eq!((list.item_count(), top.item_ix, top.offset_in_item), (650, 300, px(12.)));
        resize(&list, 10, high);
        assert_eq!((list.item_count(), list.logical_scroll_top().item_ix), (10, 10), "it ends sooner now");
    }

    #[test]
    fn a_length_reads_as_drawn() {
        assert_eq!(length(0), "");
        assert_eq!(length(12), "1 min");
        assert_eq!(length(41 * 60 + 10), "41 min");
        assert_eq!(length(3600), "1 h");
        assert_eq!(length(7 * 3600 + 34 * 60 + 29), "7 h 34 min");
    }

    #[test]
    fn what_is_not_known_leaves_no_dot() {
        assert_eq!(facts(["2026".into(), "6 songs".into(), "19 min".into()]), "2026 / 6 songs / 19 min");
        assert_eq!(facts([String::new(), "6 songs".into(), String::new()]), "6 songs");
    }

    #[test]
    fn a_row_draws_only_what_is_in_sight() {
        // Tiles begin at 18 and every 158 after that.
        assert_eq!(in_sight(0., 414., 500), 0..4);
        assert_eq!(in_sight(0., 414., 2), 0..2);
        let middle = in_sight(18. + 158. * 10., 414., 500);
        assert!(middle.contains(&9) && middle.contains(&13) && middle.len() <= 6, "{middle:?}");
        // Pulled past either end.
        assert_eq!(in_sight(-60., 414., 500).start, 0);
        assert_eq!(in_sight(90_000., 414., 20), 20..20);
    }

    #[test]
    fn a_lists_picture_is_made_of_four_albums() {
        let track = |album: &str, number: u32| Track {
            source_id: "s".into(),
            locator: Locator::Subsonic(format!("{album}{number}")),
            title: format!("{album}{number}"),
            artist: "x".into(),
            album: album.into(),
            album_artist: "x".into(),
            disc: 1,
            number,
            secs: 60,
            added: 0,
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
        let library = Library::build(["a", "b", "c", "d", "e"].iter().flat_map(|a| [track(a, 1), track(a, 2)]).collect());
        // Places are by album and number: a1 a2 b1 b2 c1 c2 d1 d2 e1 e2.
        assert_eq!(faces(&library, &[3, 2, 0, 1, 8, 5, 6]), [3, 0, 8, 5]);
        assert_eq!(faces(&library, &[3, 2, 99]), [3], "a place that is gone is passed over");
    }
}

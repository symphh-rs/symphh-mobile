//! The Search tab: songs, albums and artists of every source that is on, by
//! whatever is typed.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::words::plural;

use super::Hub;
use super::lists;
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::typing;
use crate::session::Found;

/// A search that takes no longer than this is done with each letter typed.
/// It is less than half the time a frame has.
const QUICK: Duration = Duration::from_millis(5);
/// One that takes longer waits until no letter was typed for this long.
const PAUSE: Duration = Duration::from_millis(220);
/// How many songs show before the albums and artists, which would be out of
/// reach under hundreds of them. The rest is a tap away.
const FIRST: usize = 5;

/// What the results are made of, from top to bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Heading(&'static str),
    Song(usize),
    /// Where the rest of the songs is.
    AllSongs,
    Albums,
    Artist(usize),
    End,
}

/// The lines for this many songs, albums and artists. `all`: every song was
/// asked for.
fn lines_for(songs: usize, albums: usize, artists: usize, all: bool) -> Vec<Line> {
    let mut lines = Vec::new();
    // One more song takes no more room than a line saying that there is one.
    let shown = if all || songs <= FIRST + 1 { songs } else { FIRST };
    if songs > 0 {
        lines.push(Line::Heading("Tracks"));
        lines.extend((0..shown).map(Line::Song));
    }
    if shown < songs {
        lines.push(Line::AllSongs);
    }
    if albums > 0 {
        lines.extend([Line::Heading("Albums"), Line::Albums]);
    }
    if artists > 0 {
        lines.push(Line::Heading("Artists"));
        lines.extend((0..artists).map(Line::Artist));
    }
    if !lines.is_empty() {
        lines.push(Line::End);
    }
    lines
}

pub struct Search {
    hub: Hub,
    input: Entity<InputState>,
    /// What was searched for last, and in which state of the library.
    asked: (String, u64),
    songs: Rc<Vec<usize>>,
    albums: Vec<usize>,
    artists: Vec<usize>,
    all_songs: bool,
    lines: Vec<Line>,
    /// How long the last search took. The first one waits, since it is not
    /// known yet.
    took: Duration,
    /// A search that waits for a pause in the typing.
    waiting: Option<Task<()>>,
    /// The state of the library that was got ready to be searched.
    ready_for: Option<u64>,
    scroll: ListState,
    albums_scroll: ScrollHandle,
    _watching: Subscription,
}

impl Search {
    pub fn new(hub: Hub, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search all sources"));
        let watching = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.typed(cx),
            // The keyboard's own button is for being done with it.
            InputEvent::PressEnter { .. } => this.typed_all(window, cx),
            _ => {}
        });
        Self {
            hub,
            input,
            asked: Default::default(),
            songs: Rc::default(),
            albums: Vec::new(),
            artists: Vec::new(),
            all_songs: false,
            lines: Vec::new(),
            took: PAUSE,
            waiting: None,
            ready_for: None,
            scroll: lists::new_list(),
            albums_scroll: ScrollHandle::new(),
            _watching: watching,
        }
    }

    fn typed_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look(cx);
        window.blur(cx);
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        if self.took <= QUICK || self.input.read(cx).value().trim().is_empty() {
            self.look(cx);
            return;
        }
        // Takes the place of one that was waiting, which is dropped.
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, |this, cx| this.look(cx)).ok();
        }));
    }

    /// Search for what is typed now, unless that was done already.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        let text = self.input.read(cx).value().trim().to_string();
        let session = self.hub.session.read(cx);
        let rev = session.library_rev;
        if self.asked.0 == text && self.asked.1 == rev {
            return;
        }
        let started = Instant::now();
        let Found { tracks, albums, artists } = session.search(&text);
        if !text.is_empty() {
            self.took = started.elapsed();
            self.ready_for = Some(rev);
        }
        if self.asked.0 != text {
            // Something else: from the top.
            self.all_songs = false;
            self.scroll.reset(0);
            self.albums_scroll.set_offset(Point::default());
        }
        self.asked = (text, rev);
        (self.songs, self.albums, self.artists) = (Rc::new(tracks), albums, artists);
        self.lay_out();
        cx.notify();
    }

    fn lay_out(&mut self) {
        self.lines = lines_for(self.songs.len(), self.albums.len(), self.artists.len(), self.all_songs);
        lists::resize(&self.scroll, self.lines.len());
    }

    /// The first search in a library takes longer than those after it: the
    /// names are made ready for it, Japanese ones with their readings. Have
    /// that done while the page comes up, and not with the first letter.
    fn get_ready(&mut self, cx: &mut Context<Self>) {
        let rev = self.hub.session.read(cx).library_rev;
        if self.ready_for == Some(rev) {
            return;
        }
        self.ready_for = Some(rev);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            this.update(cx, |this, cx| {
                let session = this.hub.session.read(cx);
                session.search("a");
                let started = Instant::now();
                session.search("a");
                this.took = started.elapsed();
            })
            .ok();
        })
        .detach();
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.m3();
        match self.lines.get(n).copied().unwrap_or(Line::End) {
            Line::Heading(text) => {
                parts::section(text).w_full().when(n == 0, |first| first.pt(px(14.))).into_any_element()
            }
            Line::Song(n) => div().w_full().child(self.hub.song(("found", n), &self.songs, n, None, cx)).into_any_element(),
            Line::AllSongs => div()
                .id("all-songs")
                .h(parts::TOUCH)
                .w_full()
                .px(SIDE)
                .flex()
                .items_center()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.primary)
                .active(|style| style.opacity(0.7))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.all_songs = true;
                    this.lay_out();
                    cx.notify();
                }))
                .child(format!("Show all {}", plural(self.songs.len(), "track")))
                .into_any_element(),
            Line::Albums => {
                let artist = |album: &symphh_engine::library::Album| album.artist.clone();
                lists::album_strip("found-albums", &self.albums, &self.albums_scroll, &self.hub, artist, window, cx)
            }
            Line::Artist(n) => {
                let Some(&place) = self.artists.get(n) else { return div().into_any_element() };
                div().w_full().child(lists::artist_row(("found-artist", n), place, &self.hub, cx)).into_any_element()
            }
            Line::End => div().h(lists::END).into_any_element(),
        }
    }

    fn draw_field(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let typed = !self.input.read(cx).value().is_empty();
        let this = cx.entity().downgrade();
        let on_return = move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.typed_all(window, cx)).ok();
        };
        h_flex()
            .id("search-field")
            .flex_none()
            .mx(px(14.))
            .mt(px(8.))
            .h(parts::TOUCH)
            .pl(px(16.))
            .rounded_full()
            .bg(p.surface_container_high)
            // The icon and the ends are part of the field too.
            .on_click(cx.listener(|this, _, window, cx| {
                this.input.update(cx, |input, cx| input.focus(window, cx));
            }))
            .child(parts::icon(Lucide::Search, 18., p.on_surface_variant))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .pl(px(10.))
                    .child(Input::new(&self.input).appearance(false).px_0().text_size(px(14.5)).text_color(p.on_surface))
                    .child(typing::listen_for_return(&self.input, self.input.focus_handle(cx), Rc::new(on_return))),
            )
            .when(typed, |field| {
                field.child(parts::icon_button("clear", Lucide::X, p.on_surface_variant, p).on_click(cx.listener(
                    |this, _, window, cx| {
                        cx.stop_propagation();
                        this.input.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                            input.focus(window, cx);
                        });
                        this.look(cx);
                    },
                )))
            })
            .when(!typed, |field| field.pr(px(16.)))
    }
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let rev = self.hub.session.read(cx).library_rev;
        if self.asked.0.is_empty() {
            self.get_ready(cx);
        } else if self.asked.1 != rev {
            // What was found are places in a library that is no more.
            self.look(cx);
        }
        let waiting = self.waiting.is_some();
        let body = if !self.lines.is_empty() {
            div()
                .id("results")
                .size_full()
                // Whoever scrolls has done typing. The keyboard covers half
                // of what was found.
                .on_scroll(cx.listener(|this, _, window, cx| {
                    if this.input.read(cx).focus_handle(cx).is_focused(window) {
                        window.blur(cx);
                    }
                }))
                .child(lists::draw(&self.scroll, &self.hub, Self::line, window, cx))
                .into_any_element()
        } else if self.asked.0.is_empty() {
            parts::quiet("Songs, albums and artists, by any part of their names.", p)
                .px(px(40.))
                .pt(px(28.))
                .text_center()
                .line_height(relative(1.5))
                .into_any_element()
        } else if waiting {
            div().into_any_element()
        } else {
            parts::empty(Lucide::Search, "Nothing found", format!("Nothing in your sources fits “{}”.", self.asked.0), p)
                .into_any_element()
        };
        v_flex()
            .size_full()
            .child(self.draw_field(p, cx))
            .child(div().w_full().flex_1().min_h_0().pt(px(2.)).child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::{Line, lines_for};
    use Line::{Albums, AllSongs, Artist, End, Heading, Song};

    #[test]
    fn each_group_shows_when_it_has_something() {
        assert_eq!(lines_for(0, 0, 0, false), []);
        assert_eq!(lines_for(1, 1, 1, false), [
            Heading("Tracks"), Song(0), Heading("Albums"), Albums, Heading("Artists"), Artist(0), End,
        ]);
        assert_eq!(lines_for(0, 0, 2, false), [Heading("Artists"), Artist(0), Artist(1), End]);
    }

    #[test]
    fn many_songs_do_not_hide_the_albums() {
        let lines = lines_for(300, 2, 0, false);
        assert_eq!(lines[6..], [AllSongs, Heading("Albums"), Albums, End]);
        assert_eq!(lines_for(300, 2, 0, true).len(), 1 + 300 + 3);
        // Six fit as well as five and a line about the sixth.
        assert!(!lines_for(6, 0, 0, false).contains(&AllSongs));
    }
}

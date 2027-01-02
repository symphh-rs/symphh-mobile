//! Now playing: Queue. A tap plays a song, the grip at its right moves it,
//! a swipe to the left takes it out.
//!
//! A queue can hold thousands of songs, so only the rows in view are drawn,
//! and a finger is followed by a layer over the list and not by its rows:
//! the row it took hold of may be scrolled away under it.
//!
//! Of a long one only some songs are shown, from the playing one on, until
//! all are asked for. Rows are counted from the first one shown: `Shown` says
//! which place in the queue that is.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::Track;
use symphh_engine::words::plural;

use super::NowPlaying;
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::scrollbar::{self, Scrolls};
use crate::look::seek::settled;
use crate::look::touch::{Aside, Grasp, Hold, Pull, held, pulled};
use crate::screens::Sheet;
use crate::session::{Session, shortened};

/// How wide the strip at the right is that a finger takes hold of.
const GRIP: Pixels = px(52.);
/// How quickly rows make room and come to rest.
const SPEED: f32 = 18.;

/// A song on its way to another place.
struct Carried {
    from: usize,
    /// Where it would land now.
    to: usize,
    /// Where the free place is drawn, in rows. It follows `to`.
    gap: f32,
    /// How far down in the row the finger has hold of it.
    grip: f32,
    /// Where the finger is, from the top of the list.
    finger: f32,
    track: Box<Track>,
    /// Let go: how far below its place it still is. It glides there, in a
    /// queue that has the new order already.
    rest: Option<f32>,
}

impl Carried {
    /// How far below the list's top its row is, for one that is held. It
    /// stays in the list, wherever the finger goes.
    fn top(&self, height: f32) -> f32 {
        (self.finger - self.grip).clamp(0., (height - f32::from(parts::row_height())).max(0.))
    }
}

/// A row on its way out to the left.
struct Swiped {
    row: usize,
    /// How far the finger went, and where the row is drawn for it.
    pulled: f32,
    x: f32,
    /// Let go: where it comes to rest.
    to: Option<f32>,
}

impl Swiped {
    /// No finger has hold of it any more.
    fn released(&mut self, pull: Pull, width: f32) {
        self.to = Some(if pull == Pull::LetGo && goes_out(self.x, width) { -width } else { 0. });
    }

    /// Let go so far out that its song is taken from the queue.
    fn leaves(&self) -> bool {
        self.to.is_some_and(|to| to < 0.)
    }
}

/// Which songs of the queue are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    from: usize,
    /// How many at most, or all of them.
    most: Option<usize>,
}

impl Shown {
    /// From the playing one on. Near the end of the queue it is the last ones,
    /// so that there are always as many as there can be.
    fn around(at: usize, most: usize, len: usize) -> Self {
        Self { from: at.min(len.saturating_sub(most)), most: Some(most) }
    }

    fn has(&self, at: usize) -> bool {
        at >= self.from && self.most.is_none_or(|most| at < self.from + most)
    }

    /// How many that are in a queue of so many songs.
    fn rows(&self, len: usize) -> usize {
        let rest = len.saturating_sub(self.from);
        self.most.map_or(rest, |most| rest.min(most))
    }
}

pub struct QueuePane {
    scroll: UniformListScrollHandle,
    /// Somebody else chooses the songs, and the list of it then.
    led: bool,
    led_scroll: UniformListScrollHandle,
    /// The queue as this last saw it, and how long it plays.
    rev: u64,
    count: SharedString,
    shown: Shown,
    grasp: Grasp,
    carried: Option<Carried>,
    swiped: Option<Swiped>,
    aside: Aside,
    /// The rows from here on close up over one that was taken out: by how
    /// much of a row they are still too low.
    closing: Option<(usize, f32)>,
}

impl QueuePane {
    pub fn new() -> Self {
        Self {
            scroll: UniformListScrollHandle::new(),
            led: false,
            led_scroll: UniformListScrollHandle::new(),
            rev: u64::MAX,
            count: SharedString::default(),
            shown: Shown { from: 0, most: None },
            grasp: Grasp::default(),
            carried: None,
            swiped: None,
            aside: Aside::default(),
            closing: None,
        }
    }

    /// Have the playing song in view, and no more of a long queue than the
    /// settings say.
    pub fn opened(&mut self, session: &Session) {
        self.let_go();
        self.shown = Shown::around(session.at, session.own.queue_shows, session.queue.len());
        self.scroll.scroll_to_item_strict(session.at - self.shown.from, ScrollStrategy::Center);
    }

    /// Every song of the queue, with those that are seen where they are.
    fn show_all(&mut self) {
        self.let_go();
        let above = self.shown.from as f32 * f32::from(parts::row_height());
        self.shown = Shown { from: 0, most: None };
        // How far it can go is known only once it is laid out.
        self.scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-self.scrolled() - above)));
    }

    /// The session changed. A queue that is not the one a finger works on any
    /// more takes the row out of its hand.
    pub fn heard(&mut self, session: &Session) {
        let led = session.following().is_some();
        if led && !self.led {
            self.led_scroll = UniformListScrollHandle::new();
        }
        let back = std::mem::replace(&mut self.led, led) && !led;
        // The music has gone on to a song that is not among those shown, or
        // one's own queue is back.
        if back || !self.shown.has(session.at) {
            self.opened(session);
        }
        if self.rev == session.queue_rev {
            return;
        }
        self.rev = session.queue_rev;
        self.count = summary(session.queue.len(), session.queue.iter().map(|track| u64::from(track.secs)).sum());
        self.let_go();
    }

    fn let_go(&mut self) {
        self.grasp.let_go();
        self.aside.let_go();
        self.carried = None;
        self.swiped = None;
        self.closing = None;
    }

    /// How far the list is scrolled down.
    fn scrolled(&self) -> f32 {
        -f32::from(self.scroll.0.borrow().base_handle.offset().y)
    }

    /// How high the list is.
    fn height(&self) -> f32 {
        f32::from(self.scroll.0.borrow().base_handle.bounds().size.height)
    }

    fn scroll_to(&self, top: f32) {
        let state = self.scroll.0.borrow();
        let most = f32::from(state.base_handle.max_offset().y);
        state.base_handle.set_offset(point(px(0.), px(-top.clamp(0., most.max(0.)))));
    }

    /// The row at `y` from the top of the list.
    fn row_at(&self, y: f32, count: usize) -> Option<usize> {
        let row = ((y + self.scrolled()) / f32::from(parts::row_height())).floor();
        (row >= 0. && row < count as f32).then_some(row as usize)
    }

    /// Bring what moves up to now. True while it does. The place of a row that
    /// has gone out of sight is given back, to be taken out of the queue.
    fn step(&mut self, seconds: f32, count: usize) -> (bool, Option<usize>) {
        let row = f32::from(parts::row_height());
        let height = self.height();
        let mut moving = false;
        if let Some((_, share)) = &mut self.closing {
            *share = settled(*share, 0., seconds, SPEED);
            moving = true;
            if *share == 0. {
                self.closing = None;
            }
        }
        let held = self.carried.as_ref().filter(|carried| carried.rest.is_none());
        if let Some(speed) = held.map(|carried| edge_speed(carried.finger, height)).filter(|speed| *speed != 0.) {
            self.scroll_to(self.scrolled() + speed * seconds);
        }
        let scrolled = self.scrolled();
        if let Some(carried) = &mut self.carried {
            moving = true;
            if carried.rest.is_none() {
                carried.to = landing(carried.top(height) + scrolled, row, count);
            }
            carried.gap = settled(carried.gap, carried.to as f32, seconds, SPEED);
            if let Some(rest) = &mut carried.rest {
                *rest = settled(*rest, 0., seconds, SPEED);
                if rest.abs() < 0.5 && carried.gap == carried.to as f32 {
                    self.carried = None;
                }
            }
        }
        let mut gone = None;
        if let Some(swiped) = &mut self.swiped
            && let Some(to) = swiped.to
        {
            moving = true;
            swiped.x = settled(swiped.x, to, seconds, SPEED);
            if (swiped.x - to).abs() < 1. {
                gone = swiped.leaves().then_some(swiped.row);
                self.swiped = None;
            }
        }
        (moving, gone)
    }

    /// How far row `n` of the queue as it is now is drawn from its place.
    fn moved_by(&self, n: usize) -> f32 {
        let row = f32::from(parts::row_height());
        if let Some((from, share)) = self.closing {
            return if n >= from { share * row } else { 0. };
        }
        let Some(carried) = &self.carried else { return 0. };
        // Let go, the queue has the new order: where was this one before?
        let was = if carried.rest.is_some() { before(n, carried.from, carried.to) } else { n };
        (was as f32 + room(was, carried.from, carried.gap) - n as f32) * row
    }
}

/// "12 songs / 38 min"
fn summary(songs: usize, seconds: u64) -> SharedString {
    // To the nearest minute, and never none at all for a little music.
    let minutes = ((seconds + 30) / 60).max(u64::from(seconds > 0));
    let time = match (minutes / 60, minutes % 60) {
        (0, 0) => return plural(songs, "song").into(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    };
    format!("{} / {time}", plural(songs, "song")).into()
}

/// The place where a row lands whose top is `top` below that of the first of
/// `count` rows: the one it covers most of.
fn landing(top: f32, row: f32, count: usize) -> usize {
    ((top / row).round().max(0.) as usize).min(count.saturating_sub(1))
}

/// By how much of a row the song at `n` moves to make room, while the one
/// `from` is carried and its free place is drawn at `gap`.
fn room(n: usize, from: usize, gap: f32) -> f32 {
    match n.cmp(&from) {
        std::cmp::Ordering::Less => (n as f32 + 1. - gap).clamp(0., 1.),
        std::cmp::Ordering::Equal => gap - n as f32,
        std::cmp::Ordering::Greater => -(gap - n as f32 + 1.).clamp(0., 1.),
    }
}

/// Where the song that is at `n` now was before the one `from` went `to`.
fn before(n: usize, from: usize, to: usize) -> usize {
    if n == to {
        from
    } else if from < to && (from..to).contains(&n) {
        n + 1
    } else if to < from && (to..=from).contains(&n) {
        n - 1
    } else {
        n
    }
}

/// How fast the list scrolls, in points a second, while a carried song is
/// held `y` below its top: quicker the nearer it is to an edge.
fn edge_speed(y: f32, height: f32) -> f32 {
    const ZONE: f32 = 64.;
    const MOST: f32 = 900.;
    // On a very low list the middle still has to be a place of rest.
    let zone = ZONE.min(height / 3.).max(1.);
    let near = |distance: f32| (1. - distance / zone).clamp(0., 1.).powi(2) * MOST;
    near(height - y) - near(y)
}

/// Where a row is drawn that was pulled `pulled` to the side. It goes only to
/// the left, and the playing one gives way a little and no more.
fn swipe_to(pulled: f32, stays: bool) -> f32 {
    if stays { (pulled * 0.25).clamp(-28., 0.) } else { pulled.min(0.) }
}

/// Whether a row let go at `x` goes out.
fn goes_out(x: f32, width: f32) -> bool {
    x < -(width * 0.3).min(130.)
}

impl NowPlaying {
    pub(super) fn draw_queue(&mut self, seconds: f32, width: Pixels, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        if let Some(theirs) = session.following() {
            return self.draw_led(shortened(&theirs.user, 24), p, cx);
        }
        let count = self.queue.shown.rows(session.queue.len());
        let (moving, gone) = self.queue.step(seconds, count);
        if moving {
            window.request_animation_frame();
        }
        if let Some(row) = gone {
            // The queue is changed after this frame, not in the middle of it.
            let view = cx.entity().downgrade();
            window.defer(cx, move |_, cx| {
                view.update(cx, |this, cx| this.take_out(row, f32::from(width), cx)).ok();
            });
        }
        let hub = self.hub.clone();
        v_flex()
            .size_full()
            .child(
                self.head()
                    .child(self.draw_close(p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(parts::headline("Queue", 21.))
                            .child(parts::quiet(self.queue.count.clone(), p).text_size(px(12.5))),
                    )
                    .child(
                        parts::icon_button("queue-menu", Lucide::EllipsisVertical, p.on_surface_variant, p)
                            .on_click(move |_, window, cx| hub.sheet(Sheet::Queue, window, cx)),
                    ),
            )
            .child(self.draw_songs(p, cx))
            .child(self.draw_small_controls(p, cx))
    }

    /// The queue while somebody else chooses the songs: theirs, and one's own
    /// for later.
    fn draw_led(&self, name: String, p: Palette, cx: &mut Context<Self>) -> Div {
        let (own, at) = self.hub.session.read(cx).own_queue();
        let rows = match own.len().saturating_sub(at) {
            0 => 1,
            own => own + 2,
        };
        let list = uniform_list(
            "led-songs",
            rows,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|n| this.draw_led_row(n, cx)).collect()),
        )
        .track_scroll(&self.queue.led_scroll)
        .size_full();
        let leave = parts::pill("leave-queue", None, "Leave", true, p).flex_none().h(px(40.)).px(px(18.)).on_click(cx.listener(
            |this, _, _, cx| this.hub.session.update(cx, |session, cx| session.leave_along(cx)),
        ));
        let bar = scrollbar::bar(Scrolls::Page(self.queue.led_scroll.0.borrow().base_handle.clone()), px(0.)).beside();
        v_flex()
            .size_full()
            .child(
                self.head()
                    .pr(px(16.))
                    .child(self.draw_close(p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(parts::headline(format!("With {name}"), 21.).truncate())
                            .child(parts::quiet("They choose the songs", p).text_size(px(12.5))),
                    )
                    .child(leave),
            )
            .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(bar))
            .child(self.draw_small_controls(p, cx))
    }

    /// Their song comes first, then a heading, then one's own songs from the
    /// one that was on.
    fn draw_led_row(&self, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        let frame = div().w_full().h(parts::row_height());
        if n == 1 {
            let heading = parts::headline("Yours, when you leave", 16.);
            return frame.flex().items_end().px(SIDE).pb(px(8.)).child(heading).into_any_element();
        }
        let (own, at) = session.own_queue();
        let track = if n == 0 { session.current() } else { own.get(at + n - 2).map(|song| &**song) };
        let Some(track) = track else { return frame.into_any_element() };
        let words = parts::two_lines(track.title.clone(), track.artist.clone(), if n == 0 { p.primary } else { p.on_surface }, p);
        let cover = parts::cover(track.cover.as_ref(), &track.album, px(46.), px(9.));
        if n > 0 {
            let row = h_flex().size_full().px(px(18.)).gap_3().opacity(0.5);
            return frame.child(row.child(cover).child(words)).into_any_element();
        }
        let (menu, pressed) = (self.hub.clone(), Box::new(track.clone()));
        let row = parts::row("led-song", true, p).child(cover).child(words);
        let row = parts::long_press(row, move |window, cx| {
            menu.sheet(Sheet::Song { track: pressed.clone(), queued: Some(0), listed: None }, window, cx);
        });
        frame.child(row).into_any_element()
    }

    fn draw_songs(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let carried = self.queue.carried.as_ref();
        let Shown { from, .. } = self.queue.shown;
        let count = self.queue.shown.rows(session.queue.len());
        let more = session.queue.len() - count;
        let rows = uniform_list(
            "songs",
            count + usize::from(more > 0),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range.map(|n| if n < count { this.draw_song(n, cx) } else { this.draw_more(n, more, cx) }).collect()
            }),
        )
        .track_scroll(&self.queue.scroll)
        .size_full();
        // The carried song floats over the others.
        let float = carried.map(|carried| {
            let row = f32::from(parts::row_height());
            let top = match carried.rest {
                None => carried.top(self.queue.height()),
                Some(rest) => carried.to as f32 * row - self.queue.scrolled() + rest,
            };
            let on = match carried.rest {
                None => session.at == from + carried.from,
                Some(_) => session.at == from + carried.to,
            };
            div().absolute().top(px(top)).left_0().w_full().child(
                song("carried", &carried.track, on, p)
                    .when(!on, |row| row.bg(p.surface_container_highest))
                    .shadow(vec![BoxShadow::new(px(0.), px(6.), black().opacity(0.35)).blur_radius(px(18.))]),
            )
        });
        let view = cx.entity().downgrade();
        let swipes = pulled(&self.queue.aside, move |pull, start, bounds, _, cx| {
            let (y, width) = (f32::from(start.y - bounds.top()), f32::from(bounds.size.width));
            view.update(cx, |this, cx| this.pull(pull, y, width, cx)).ok();
        });
        let view = cx.entity().downgrade();
        let grips = held(
            &self.queue.grasp,
            |at, bounds| at.x > bounds.right() - GRIP,
            move |hold, at, bounds, _, cx| {
                let y = (at.y - bounds.top()).clamp(px(0.), bounds.size.height);
                view.update(cx, |this, cx| this.carry(hold, f32::from(y), cx)).ok();
            },
        );
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(rows)
            .children(float)
            .child(swipes)
            .child(grips)
            .child(scrollbar::bar(Scrolls::Page(self.queue.scroll.0.borrow().base_handle.clone()), px(0.)).beside())
    }

    /// The last row, while there are songs that are not shown.
    fn draw_more(&self, n: usize, more: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.m3();
        let show = parts::pill("show-more", None, "Show more", false, p).flex_none().w(px(132.)).on_click(cx.listener(|this, _, _, cx| {
            this.queue.show_all();
            cx.notify();
        }));
        div()
            .relative()
            .w_full()
            .h(parts::row_height())
            .child(
                h_flex()
                    .absolute()
                    .top(px(self.queue.moved_by(n)))
                    .left_0()
                    .size_full()
                    .px(SIDE)
                    .gap(px(14.))
                    .child(show)
                    .child(parts::quiet(format!("{} in the queue", plural(more, "other song")), p)),
            )
            .into_any_element()
    }

    /// Row `n`, wherever it is drawn right now.
    fn draw_song(&self, n: usize, cx: &App) -> AnyElement {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        let place = self.queue.shown.from + n;
        let is_on = place == session.at;
        let frame = div().relative().w_full().h(parts::row_height());
        let Some(track) = session.queue.get(place) else { return frame.into_any_element() };
        if let Some(carried) = &self.queue.carried {
            let row = if carried.rest.is_some() { carried.to } else { carried.from };
            if row == n {
                return frame.into_any_element();
            }
        }
        let x = self.queue.swiped.as_ref().filter(|swiped| swiped.row == n).map_or(0., |swiped| swiped.x);
        let (hub, menu, pressed) = (self.hub.clone(), self.hub.clone(), Box::new(Track::clone(track)));
        let row = song(("song", place), track, is_on, p).on_click(move |_, _, cx| {
            hub.session.update(cx, |session, cx| {
                // Tapped while it is on: it goes on or stops, not over.
                if session.at == place { session.toggle(cx) } else { session.play_queued(place, cx) }
            });
        });
        let row = parts::long_press(row, move |window, cx| {
            menu.sheet(Sheet::Song { track: pressed.clone(), queued: Some(place), listed: None }, window, cx);
        });
        // What comes to light behind a row that is pulled away.
        let bin = (x < 0. && !is_on).then(|| {
            div()
                .absolute()
                .top(px(2.))
                .bottom(px(2.))
                .right(px(8.))
                .w(px((-x).max(1.)))
                .overflow_hidden()
                .rounded(px(14.))
                .bg(p.error.opacity(0.22))
                .child(div().absolute().top_0().right(px(18.)).h_full().flex().items_center().child(parts::icon(Lucide::Trash, 20., p.error)))
        });
        frame
            .children(bin)
            .child(div().absolute().top(px(self.queue.moved_by(n))).left(px(x)).w_full().child(row))
            .into_any_element()
    }

    /// A song on its way to another place.
    fn carry(&mut self, hold: Hold, y: f32, cx: &mut Context<Self>) {
        match hold {
            Hold::Down => {
                let session = self.hub.session.read(cx);
                // While one goes out, the rows are about to move.
                if self.queue.swiped.as_ref().is_some_and(Swiped::leaves) {
                    return;
                }
                self.queue.swiped = None;
                self.queue.closing = None;
                let shown = self.queue.shown;
                self.queue.carried = self.queue.row_at(y, shown.rows(session.queue.len())).and_then(|from| {
                    Some(Carried {
                        from,
                        to: from,
                        gap: from as f32,
                        grip: (y + self.queue.scrolled()) % f32::from(parts::row_height()),
                        finger: y,
                        track: Box::new(Track::clone(session.queue.get(shown.from + from)?)),
                        rest: None,
                    })
                });
            }
            Hold::Moved => {
                if let Some(carried) = &mut self.queue.carried {
                    carried.finger = y;
                }
            }
            Hold::Up | Hold::Lost => {
                let (scrolled, height) = (self.queue.scrolled(), self.queue.height());
                let Some(mut carried) = self.queue.carried.take().filter(|carried| carried.rest.is_none()) else { return };
                if hold == Hold::Lost {
                    carried.to = carried.from;
                }
                if carried.to != carried.from {
                    let first = self.queue.shown.from;
                    let moved = self.change_queue(cx, |session, cx| session.move_queued(first + carried.from, first + carried.to, cx));
                    if !moved {
                        carried.to = carried.from;
                    }
                }
                let top = carried.top(height) + scrolled;
                carried.rest = Some(top - carried.to as f32 * f32::from(parts::row_height()));
                self.queue.carried = Some(carried);
            }
        }
        cx.notify();
    }

    fn take_out(&mut self, row: usize, width: f32, cx: &mut Context<Self>) {
        let place = self.queue.shown.from + row;
        if self.change_queue(cx, |session, cx| session.remove_queued(place, cx)) {
            self.queue.closing = Some((row, 1.));
        } else {
            self.queue.swiped = Some(Swiped { row, pulled: 0., x: -width, to: Some(0.) });
        }
        cx.notify();
    }

    /// Change the queue from here. False when the session would not have it,
    /// which it cannot in the last seconds of some songs.
    fn change_queue(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Session, &mut Context<Session>)) -> bool {
        let before = self.hub.session.read(cx).queue_rev;
        self.hub.session.update(cx, change);
        // Known about before the session tells, which would end what moves.
        let session = self.hub.session.read(cx);
        self.queue.heard(session);
        session.queue_rev != before
    }

    /// A row pulled to the side by a finger, or let go.
    fn pull(&mut self, pull: Pull, y: f32, width: f32, cx: &mut Context<Self>) {
        let session = self.hub.session.read(cx);
        let shown = self.queue.shown;
        let (at, count) = (session.at, shown.rows(session.queue.len()));
        // One that is on its way out is not caught up with.
        if self.queue.swiped.as_ref().is_some_and(Swiped::leaves) {
            return;
        }
        let Pull::By(by) = pull else {
            if let Some(swiped) = &mut self.queue.swiped {
                swiped.released(pull, width);
                cx.notify();
            }
            return;
        };
        if self.queue.swiped.as_ref().is_none_or(|swiped| swiped.to.is_some()) {
            self.queue.swiped = self.queue.row_at(y, count).map(|row| Swiped { row, pulled: 0., x: 0., to: None });
        }
        if let Some(swiped) = &mut self.queue.swiped {
            swiped.pulled += by;
            swiped.x = swipe_to(swiped.pulled, shown.from + swiped.row == at);
        }
        cx.notify();
    }
}

/// How a song looks in the queue.
fn song(id: impl Into<ElementId>, track: &Track, on: bool, p: Palette) -> Stateful<Div> {
    parts::row(id, on, p)
        .child(parts::cover(track.cover.as_ref(), &track.album, px(46.), px(9.)))
        .child(parts::two_lines(track.title.clone(), track.artist.clone(), if on { p.primary } else { p.on_surface }, p))
        .child(h_flex().flex_none().w(px(26.)).justify_end().child(parts::icon(Lucide::GripVertical, 18., p.outline)))
}

#[cfg(test)]
mod tests {
    use super::{Pull, Shown, Swiped, before, edge_speed, goes_out, landing, room, summary, swipe_to};

    #[test]
    fn a_queue_is_summed_up() {
        assert_eq!(summary(12, 38 * 60 + 10).as_ref(), "12 songs / 38 min");
        assert_eq!(summary(1, 20).as_ref(), "1 song / 1 min");
        assert_eq!(summary(5000, 3600 * 300).as_ref(), "5,000 songs / 300 h");
        assert_eq!(summary(40, 2 * 3600 + 300).as_ref(), "40 songs / 2 h 5 min");
        assert_eq!(summary(3, 0).as_ref(), "3 songs", "how long is not known");
    }

    #[test]
    fn a_long_queue_is_shown_from_the_playing_song_on() {
        assert_eq!(Shown::around(0, 20, 707), Shown { from: 0, most: Some(20) });
        let shown = Shown::around(300, 20, 707);
        assert_eq!((shown.from, shown.rows(707)), (300, 20));
        assert!(shown.has(300) && shown.has(319) && !shown.has(320) && !shown.has(299));
        // Its last ones are as many as the others, and a short one is whole.
        assert_eq!(Shown::around(700, 20, 707).from, 687);
        assert_eq!((Shown::around(5, 20, 12).from, Shown::around(5, 20, 12).rows(12)), (0, 12));
        assert_eq!(Shown::around(0, 20, 0).rows(0), 0);
    }

    #[test]
    fn asked_for_all_of_them_it_shows_all() {
        let all = Shown { from: 0, most: None };
        assert_eq!(all.rows(707), 707);
        assert!(all.has(706));
    }

    #[test]
    fn a_song_lands_on_the_row_it_covers_most_of() {
        assert_eq!(landing(0., 60., 5), 0);
        assert_eq!(landing(-200., 60., 5), 0);
        assert_eq!(landing(29., 60., 5), 0);
        assert_eq!(landing(31., 60., 5), 1);
        assert_eq!(landing(9000., 60., 5), 4);
        assert_eq!(landing(10., 60., 0), 0);
    }

    #[test]
    fn the_others_make_room() {
        // Carried from 2 to 4: the two between move up, no other moves.
        let moved: Vec<f32> = [0, 1, 3, 4, 5].iter().map(|&n| room(n, 2, 4.)).collect();
        assert_eq!(moved, [0., 0., -1., -1., 0.]);
        // From 3 to 1: the two between move down.
        let moved: Vec<f32> = [0, 1, 2, 4].iter().map(|&n| room(n, 3, 1.)).collect();
        assert_eq!(moved, [0., 1., 1., 0.]);
        // On the way, only the one that is passed is under way.
        assert_eq!([room(3, 2, 2.5), room(4, 2, 2.5)], [-0.5, 0.]);
        assert!((0..6).all(|n| room(n, 3, 3.) == 0.), "nothing moves before the song does");
    }

    #[test]
    fn letting_go_leaves_every_row_where_it_was_drawn() {
        for (from, to) in [(1, 4), (4, 1), (2, 2), (0, 5), (5, 0)] {
            let mut order: Vec<usize> = (0..6).collect();
            let song = order.remove(from);
            order.insert(to, song);
            for (n, was) in order.iter().enumerate() {
                assert_eq!(before(n, from, to), *was, "{from} to {to}, now at {n}");
                assert_eq!(*was as f32 + room(*was, from, to as f32), n as f32);
            }
        }
    }

    #[test]
    fn the_list_scrolls_only_near_its_edges() {
        assert_eq!(edge_speed(200., 400.), 0.);
        assert!(edge_speed(10., 400.) < edge_speed(40., 400.));
        assert!(edge_speed(40., 400.) < 0.);
        assert!(edge_speed(395., 400.) > edge_speed(360., 400.));
        assert_eq!(edge_speed(0., 400.), -edge_speed(400., 400.));
        assert_eq!(edge_speed(30., 60.), 0., "a very low list has a middle too");
    }

    #[test]
    fn a_row_goes_out_only_to_the_left() {
        assert_eq!(swipe_to(80., false), 0.);
        assert_eq!(swipe_to(-80., false), -80.);
        assert_eq!(swipe_to(-300., true), -28., "the playing one stays");
        assert!(goes_out(swipe_to(-140., false), 414.));
        assert!(!goes_out(swipe_to(-60., false), 414.));
        assert!(!goes_out(swipe_to(-300., true), 414.));
    }

    #[test]
    fn a_row_the_phone_takes_from_the_finger_stays_in_the_queue() {
        let after = |pull| {
            let mut swiped = Swiped { row: 1, pulled: -200., x: -200., to: None };
            swiped.released(pull, 414.);
            (swiped.leaves(), swiped.to)
        };
        assert_eq!(after(Pull::LetGo), (true, Some(-414.)));
        assert_eq!(after(Pull::Broken), (false, Some(0.)), "it glides back");
    }
}

//! The bar at the right edge of what scrolls: it shows how far down one is,
//! and a finger that takes hold of it gets through a long list at once.
//!
//! It comes up with the page and whenever that moves, and is gone a moment
//! later, so that it lies over nothing for long.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::*;

use super::material::Material as _;
use super::touch::{Grasp, Hold, held};

/// How wide it is, by itself and under a finger, and how far from the edge.
const WIDE: Pixels = px(5.);
const HELD: Pixels = px(9.);
const EDGE: Pixels = px(3.);
/// How far from the edge a finger gets hold of it, where nothing else is to
/// be tapped there, and beside switches and grips.
const REACH: Pixels = px(32.);
const BESIDE: Pixels = px(18.);
/// How much above and below it still counts as on it.
const AROUND: f32 = 10.;
/// However long the list is, a finger has to find it.
const LEAST: f32 = 52.;
/// How long it stays once nothing moves, and takes to go, in seconds.
const STAYS: f32 = 1.5;
const GOES: f32 = 0.3;

/// What is scrolled.
#[derive(Clone)]
pub enum Scrolls {
    List(ListState),
    Page(ScrollHandle),
}

impl Scrolls {
    /// `end` is the room under a list's last line, which it leaves out itself.
    fn place(&self, end: Pixels) -> Place {
        let (at, most, seen) = match self {
            Self::List(list) => {
                let most = list.max_offset_for_scrollbar().y;
                let most = if most > px(0.) { most + end } else { most };
                (-list.scroll_px_offset_for_scrollbar().y, most, list.viewport_bounds().size.height)
            }
            Self::Page(page) => (-page.offset().y, page.max_offset().y, page.bounds().size.height),
        };
        Place { at: at.into(), most: most.into(), seen: seen.into() }
    }

    fn go(&self, to: f32) {
        match self {
            Self::List(list) => list.set_offset_from_scrollbar(point(px(0.), px(-to))),
            Self::Page(page) => page.set_offset(point(page.offset().x, px(-to))),
        }
    }

    /// A list learns how high its lines are as they come to be seen. Under a
    /// finger its length stays what it was, or the bar would slip away.
    fn hold(&self, holds: bool) {
        if let Self::List(list) = self
            && list.is_scrollbar_dragging() != holds
        {
            if holds { list.scrollbar_drag_started() } else { list.scrollbar_drag_ended() }
        }
    }
}

/// How far down it is, how far that can be, and how much is seen at once.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    at: f32,
    most: f32,
    seen: f32,
}

/// Where the bar is on its way from the top to the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Thumb {
    top: f32,
    length: f32,
    /// How far down it gets, and what the page has scrolled there.
    way: f32,
    most: f32,
}

impl Thumb {
    /// None where all of it is seen, or there is no room for a bar.
    fn of(place: Place, track: f32) -> Option<Self> {
        if place.most < 1. || track < LEAST * 1.5 {
            return None;
        }
        let length = (track * place.seen / (place.seen + place.most)).clamp(LEAST, track * 0.95);
        let way = track - length;
        Some(Self { top: (place.at / place.most).clamp(0., 1.) * way, length, way, most: place.most })
    }

    fn is_at(&self, y: f32) -> bool {
        (self.top - AROUND..self.top + self.length + AROUND).contains(&y)
    }

    /// How far down the page is with the bar's top here.
    fn scrolled(&self, top: f32) -> f32 {
        (top / self.way).clamp(0., 1.) * self.most
    }
}

/// How much of it is seen so long after the last move.
fn strength(since: f32) -> f32 {
    (1. - (since - STAYS) / GOES).clamp(0., 1.)
}

/// The finger that has hold of it: how far below its top, and where its way
/// began then. A heading that comes or goes meanwhile does not move it.
#[derive(Clone, Copy)]
struct Hand {
    grip: f32,
    from: Pixels,
}

struct Seen {
    grasp: Grasp,
    hand: Cell<Option<Hand>>,
    /// How far down the page was when it was last drawn, and since when.
    at: Cell<Option<f32>>,
    since: Cell<Instant>,
}

impl Seen {
    fn strength(&self) -> f32 {
        if self.hand.get().is_some() { 1. } else { strength(self.since.get().elapsed().as_secs_f32()) }
    }
}

struct Kept {
    seen: Rc<Seen>,
    /// Has it drawn again once it is to go.
    wakes: Option<Task<()>>,
}

impl Kept {
    fn new() -> Self {
        let seen = Seen { grasp: Grasp::default(), hand: Cell::default(), at: Cell::default(), since: Cell::new(Instant::now()) };
        Self { seen: Rc::new(seen), wakes: None }
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if self.wakes.is_some() {
            return;
        }
        let rest = (STAYS - self.seen.since.get().elapsed().as_secs_f32()).max(0.) + 0.02;
        self.wakes = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs_f32(rest)).await;
            this.update(cx, |this, cx| {
                this.wakes = None;
                cx.notify();
            })
            .ok();
        }));
    }
}

/// The bar, to lay over what it scrolls: in the same box, after it.
#[derive(IntoElement)]
pub struct ScrollBar {
    scrolls: Scrolls,
    top: Pixels,
    bottom: Pixels,
    reach: Pixels,
}

/// `end` is how much at the bottom is covered, by the small player say.
pub fn bar(scrolls: Scrolls, end: Pixels) -> ScrollBar {
    ScrollBar { scrolls, top: px(0.), bottom: end, reach: REACH }
}

impl ScrollBar {
    /// It begins this far down.
    pub fn below(mut self, top: Pixels) -> Self {
        self.top = top;
        self
    }

    /// There is something else to tap at the right edge.
    pub fn beside(mut self) -> Self {
        self.reach = BESIDE;
        self
    }
}

impl RenderOnce for ScrollBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { scrolls, bottom, reach, .. } = self;
        let p = cx.m3();
        let kept = window.use_keyed_state("scroll-bar", cx, |_, _| Kept::new());
        let seen = kept.read(cx).seen.clone();
        if seen.hand.get().is_none() {
            scrolls.hold(false);
        }
        let top = seen.hand.get().map_or(self.top, |hand| hand.from);
        let thumb = {
            let scrolls = scrolls.clone();
            move |bounds: Bounds<Pixels>| Thumb::of(scrolls.place(bottom), bounds.size.height.into())
        };

        let takes = {
            let (seen, thumb) = (seen.clone(), thumb.clone());
            move |at: Point<Pixels>, bounds: Bounds<Pixels>| {
                seen.strength() > 0. && thumb(bounds).is_some_and(|thumb| thumb.is_at((at.y - bounds.top()).into()))
            }
        };
        let grasp = seen.grasp.clone();
        let on = {
            let (seen, thumb, kept) = (seen.clone(), thumb.clone(), kept.downgrade());
            move |hold: Hold, at: Point<Pixels>, bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
                let y = f32::from(at.y - bounds.top());
                match (hold, thumb(bounds), seen.hand.get()) {
                    (Hold::Down, Some(thumb), _) => {
                        seen.hand.set(Some(Hand { grip: y - thumb.top, from: top }));
                        scrolls.hold(true);
                    }
                    (Hold::Moved, Some(thumb), Some(hand)) => scrolls.go(thumb.scrolled(y - hand.grip)),
                    (Hold::Up | Hold::Lost, ..) => {
                        seen.hand.set(None);
                        scrolls.hold(false);
                    }
                    _ => {}
                }
                seen.since.set(Instant::now());
                kept.update(cx, |_, cx| cx.notify()).ok();
            }
        };

        let drawn = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let Some(thumb) = thumb(bounds) else { return };
                let at = thumb.top / thumb.way * thumb.most;
                if seen.at.get().is_none_or(|was| (was - at).abs() > 0.5) {
                    seen.at.set(Some(at));
                    seen.since.set(Instant::now());
                }
                let strength = seen.strength();
                if strength == 0. {
                    return;
                }
                let is_held = seen.hand.get().is_some();
                let wide = if is_held { HELD } else { WIDE };
                let colour = if is_held { p.primary } else { p.on_surface_variant.opacity(0.75 * strength) };
                let corner = point(bounds.right() - EDGE - wide, bounds.top() + px(thumb.top));
                window.paint_quad(fill(Bounds::new(corner, size(wide, px(thumb.length))), colour).corner_radii(wide / 2.));
                if strength < 1. {
                    window.request_animation_frame();
                } else if !is_held {
                    kept.update(cx, |kept, cx| kept.wake(cx));
                }
            },
        );
        div()
            .absolute()
            .top(top)
            .bottom(bottom)
            .right_0()
            .w(reach)
            .child(drawn.absolute().top_0().left_0().size_full())
            .child(held(&grasp, takes, on))
    }
}

/// A page that scrolls as a whole and takes the room that is left in a
/// column, with its bar. Its controls reach to the right edge.
#[derive(IntoElement)]
pub struct Page {
    inside: Stateful<Div>,
    scroll: Option<ScrollHandle>,
    end: Pixels,
}

/// `end` is how much at the bottom is covered.
pub fn page(inside: Stateful<Div>, end: Pixels) -> Page {
    Page { inside, scroll: None, end }
}

impl Page {
    pub fn track_scroll(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }
}

impl RenderOnce for Page {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let own = window.use_keyed_state("scrolled-page", cx, |_, _| ScrollHandle::new());
        let scroll = self.scroll.unwrap_or_else(|| own.read(cx).clone());
        div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.inside.size_full().overflow_y_scroll().restrict_scroll_to_axis().track_scroll(&scroll))
            .child(bar(Scrolls::Page(scroll), self.end).beside())
    }
}

#[cfg(test)]
mod tests {
    use super::{GOES, LEAST, Place, STAYS, Thumb, strength};

    const LONG: Place = Place { at: 0., most: 42_000., seen: 800. };

    #[test]
    fn it_goes_from_the_top_to_the_bottom() {
        let top = |at| Thumb::of(Place { at, ..LONG }, 700.).map(|thumb| thumb.top);
        assert_eq!(top(0.), Some(0.));
        assert_eq!(top(21_000.), Some((700. - LEAST) / 2.));
        assert_eq!(top(42_000.), Some(700. - LEAST));
        assert_eq!(top(50_000.), Some(700. - LEAST), "never past the end");
    }

    #[test]
    fn a_finger_finds_it_in_any_list() {
        assert_eq!(Thumb::of(LONG, 700.).unwrap().length, LEAST);
        let half = Thumb::of(Place { at: 0., most: 800., seen: 800. }, 700.).unwrap();
        assert_eq!(half.length, 350., "half is seen");
        assert!(half.is_at(-5.) && half.is_at(355.) && !half.is_at(400.));
    }

    #[test]
    fn the_page_follows_the_finger() {
        let place = Place { at: 12_345., ..LONG };
        let thumb = Thumb::of(place, 700.).unwrap();
        assert!((thumb.scrolled(thumb.top) - place.at).abs() < 0.1);
        assert_eq!((thumb.scrolled(-80.), thumb.scrolled(9_000.)), (0., place.most));
    }

    #[test]
    fn there_is_none_where_all_is_seen() {
        assert_eq!(Thumb::of(Place { at: 0., most: 0., seen: 800. }, 700.), None);
        assert_eq!(Thumb::of(LONG, 40.), None, "nor where it has no room");
    }

    #[test]
    fn it_goes_a_moment_after_the_last_move() {
        assert_eq!((strength(0.), strength(STAYS)), (1., 1.));
        assert!((strength(STAYS + GOES / 2.) - 0.5).abs() < 0.01);
        assert_eq!(strength(STAYS + GOES + 0.01), 0.);
    }
}

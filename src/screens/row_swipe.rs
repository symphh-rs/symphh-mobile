//! A song in a list that a finger pulls to the side, for what the settings
//! have for that way. The queue has swipes of its own.

use std::rc::Rc;
use std::time::Instant;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::{Track, TrackKey};

use super::{Hub, Sheet, lists};
use crate::look::material::Material as _;
use crate::look::parts;
use crate::look::seek::settled;
use crate::look::touch::{Aside, Pull, pulled_from};
use crate::session::RowSwipe;

/// So near the screen's sides a swipe is the phone's own, for going back.
const EDGE: Pixels = px(24.);

/// What swiping right does, and what swiping left does.
type Ways = [RowSwipe; 2];

/// Where a row is drawn that was pulled so far to the side. The way that
/// does nothing it does not go.
fn goes_to(pulled: f32, [right, left]: Ways) -> f32 {
    let least = if left == RowSwipe::Nothing { 0. } else { f32::MIN };
    let most = if right == RowSwipe::Nothing { 0. } else { f32::MAX };
    pulled.clamp(least, most)
}

/// What a row of this width does that is let go at `x`.
fn does_at(x: f32, wide: f32, [right, left]: Ways) -> RowSwipe {
    if x.abs() <= wide / 3. {
        RowSwipe::Nothing
    } else if x > 0. {
        right
    } else {
        left
    }
}

/// Where a row is. Kept for as long as it is drawn.
struct Pulled {
    /// The song in it. Another may take its place in the list.
    song: TrackKey,
    aside: Aside,
    finger: f32,
    x: f32,
    held: bool,
    seen: Instant,
}

impl Pulled {
    fn new(song: TrackKey) -> Self {
        Self { song, aside: Aside::default(), finger: 0., x: 0., held: false, seen: Instant::now() }
    }

    /// The finger went on, or is gone. Gives what that does.
    fn moved(&mut self, pull: Pull, wide: f32, ways: Ways) -> RowSwipe {
        self.seen = Instant::now();
        let Pull::By(by) = pull else {
            self.held = false;
            return if pull == Pull::LetGo { does_at(self.x, wide, ways) } else { RowSwipe::Nothing };
        };
        if !std::mem::replace(&mut self.held, true) {
            self.finger = self.x;
        }
        self.finger += by;
        self.x = goes_to(self.finger, ways);
        RowSwipe::Nothing
    }

    /// Glide back to its place. True while it is on the way.
    fn step(&mut self) -> bool {
        let seconds = self.seen.elapsed().as_secs_f32().min(0.1);
        self.seen = Instant::now();
        if !self.held {
            self.x = settled(self.x / 100., 0., seconds, 18.) * 100.;
        }
        self.x != 0. && !self.held
    }
}

/// `row` with what its swipes do, where the settings have any.
pub fn swiped(hub: &Hub, id: ElementId, track: &Track, row: Stateful<Div>, cx: &App) -> AnyElement {
    let own = &hub.session.read(cx).own;
    let ways = [own.row_swipe_right, own.row_swipe_left];
    if ways == [RowSwipe::Nothing; 2] {
        return row.into_any_element();
    }
    SwipedRow { id: (id, "swipe").into(), hub: hub.clone(), track: Box::new(track.clone()), ways, row }.into_any_element()
}

#[derive(IntoElement)]
struct SwipedRow {
    id: ElementId,
    hub: Hub,
    track: Box<Track>,
    ways: Ways,
    row: Stateful<Div>,
}

impl RenderOnce for SwipedRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, hub, track, ways, row } = self;
        let (p, key) = (cx.m3(), track.key());
        let state = window.use_keyed_state(id, cx, |_, _| Pulled::new(key.clone()));
        let (x, moving, aside) = state.update(cx, |pulled, _| {
            if pulled.song != key {
                *pulled = Pulled::new(key.clone());
            }
            let moving = pulled.step();
            (pulled.x, moving, pulled.aside.clone())
        });
        if moving {
            window.request_animation_frame();
        }
        let liked = hub.session.read(cx).is_liked(&key);
        // What comes to light beside a row that is pulled away. It is in full
        // colour once letting go does it.
        let wide = f32::from(window.viewport_size().width);
        let behind = (x != 0.).then(|| {
            let (icon, word) = match if x > 0. { ways[0] } else { ways[1] } {
                RowSwipe::PlayNext => (Lucide::ListStart, "Play next"),
                RowSwipe::Queue => (Lucide::ListEnd, "Add to queue"),
                RowSwipe::Like if liked => (Lucide::HeartOff, "Unlike"),
                RowSwipe::Like => (Lucide::Heart, "Like"),
                RowSwipe::Playlist | RowSwipe::Nothing => (Lucide::ListPlus, "Add to playlist"),
            };
            let (back, front) = match does_at(x, wide, ways) {
                RowSwipe::Nothing => (p.secondary_container, p.on_secondary_container),
                _ => (p.primary, p.on_primary),
            };
            let words = h_flex()
                .absolute()
                .top_0()
                .h_full()
                .gap(px(8.))
                .whitespace_nowrap()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(front)
                .child(parts::icon(icon, 20., front))
                .child(word);
            div()
                .absolute()
                .top(px(2.))
                .bottom(px(2.))
                .w(px(x.abs()))
                .overflow_hidden()
                .rounded(px(14.))
                .bg(back)
                .map(|strip| match x > 0. {
                    true => strip.left(px(8.)).child(words.left(px(14.))),
                    // The icon comes to light first on this side too.
                    false => strip.right(px(8.)).child(words.right(px(14.)).flex_row_reverse()),
                })
        });
        let takes = |at: Point<Pixels>, window: &Window| at.x >= EDGE && at.x <= window.viewport_size().width - EDGE;
        let pulls = pulled_from(&aside, takes, move |pull, at, _, window, cx| {
            let wide = f32::from(window.viewport_size().width);
            let does = state.update(cx, |pulled, cx| {
                cx.notify();
                pulled.moved(pull, wide, ways)
            });
            if !matches!(pull, Pull::By(_)) {
                // Or a quick one would glide on unseen and take the next tap.
                window.defer(cx, move |window, cx| lists::stop_gliding(at, window, cx));
            }
            match does {
                RowSwipe::Nothing => {}
                RowSwipe::Playlist => {
                    let what = format!("{} / {}", track.title, track.artist).into();
                    hub.sheet(Sheet::AddTo { what, songs: Rc::new(vec![track.key()]) }, window, cx);
                }
                does => hub.session.update(cx, |session, cx| session.swiped(&track.key(), does, cx)),
            }
        });
        div()
            .relative()
            .w_full()
            .overflow_hidden()
            .children(behind)
            .child(div().relative().left(px(x)).w_full().child(row))
            .child(pulls)
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::time::Duration;

    // By name: all of GPUI would bring its own `test` along.
    use super::{Hub, Pull, Pulled, RowSwipe, does_at, goes_to};
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, AsyncApp, Bounds, Context, InteractiveElement as _, IntoElement, ParentElement as _,
        PlatformInput, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, TouchEvent, TouchId, TouchPhase, WeakEntity,
        Window, WindowBounds, WindowOptions, div, point, px, size,
    };
    use symphh_engine::library::{Library, Track};

    use crate::session::tests::{track, with_app};

    const WAYS: [RowSwipe; 2] = [RowSwipe::PlayNext, RowSwipe::Like];
    const NONE: [RowSwipe; 2] = [RowSwipe::Nothing; 2];

    #[test]
    fn past_a_third_of_the_width_a_swipe_counts() {
        let at = |x| does_at(x, 360., WAYS);
        assert_eq!([at(119.), at(-119.), at(0.)], [RowSwipe::Nothing; 3]);
        assert_eq!([at(121.), at(-121.)], WAYS);
        assert_eq!(does_at(300., 360., NONE), RowSwipe::Nothing);
    }

    #[test]
    fn a_row_goes_only_where_that_does_something() {
        assert_eq!([goes_to(80., WAYS), goes_to(-80., WAYS)], [80., -80.]);
        assert_eq!([goes_to(80., NONE), goes_to(-80., NONE)], [0., 0.]);
        assert_eq!([goes_to(80., [RowSwipe::Nothing, RowSwipe::Like]), goes_to(-80., [RowSwipe::Queue, RowSwipe::Nothing])], [0., 0.]);
    }

    #[test]
    fn a_row_let_go_glides_back() {
        let mut row = Pulled::new(track("a", "b", "c").key());
        for by in [50., 90.] {
            assert_eq!(row.moved(Pull::By(by), 360., WAYS), RowSwipe::Nothing);
        }
        // Taken back before it is let go, it does nothing.
        row.moved(Pull::By(-60.), 360., WAYS);
        assert_eq!((row.moved(Pull::LetGo, 360., WAYS), row.x), (RowSwipe::Nothing, 80.));
        row.moved(Pull::By(100.), 360., WAYS);
        assert_eq!(row.moved(Pull::LetGo, 360., WAYS), RowSwipe::PlayNext);
        for _ in 0..200 {
            row.seen -= Duration::from_millis(16);
            row.step();
        }
        assert_eq!(row.x, 0.);
    }

    /// Songs in a page that scrolls.
    struct Page {
        hub: Hub,
        list: Rc<Vec<usize>>,
        scroll: ScrollHandle,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let rows: Vec<_> = (0..self.list.len()).map(|n| self.hub.song(("song", n), &self.list, n, None, cx)).collect();
            div().id("page").size_full().overflow_y_scroll().track_scroll(&self.scroll).children(rows)
        }
    }

    /// A finger comes down, goes along these points and is lifted.
    fn finger(window: AnyWindowHandle, way: &[(f32, f32)], lifts: bool, cx: &mut AsyncApp) {
        let last = way.len() - 1;
        for (n, &(x, y)) in way.iter().enumerate() {
            let mut phases = vec![if n == 0 { TouchPhase::Started } else { TouchPhase::Moved }];
            phases.extend((n == last && lifts).then_some(TouchPhase::Ended));
            for phase in phases {
                touch(window, phase, (x, y), cx);
            }
        }
    }

    fn touch(window: AnyWindowHandle, phase: TouchPhase, (x, y): (f32, f32), cx: &mut AsyncApp) {
        window
            .update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                let touch = TouchEvent { id: TouchId(1), phase, position: point(px(x), px(y)), ..Default::default() };
                window.dispatch_event(PlatformInput::Touch(touch), cx);
            })
            .unwrap();
    }

    /// What moves comes to rest.
    async fn settle(window: AnyWindowHandle, cx: &mut AsyncApp) {
        for _ in 0..12 {
            cx.background_executor().timer(Duration::from_millis(60)).await;
            window.update(cx, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
        }
    }

    #[test]
    fn a_finger_swipes_scrolls_and_taps() {
        with_app("row-swipe", async |session, cx| {
            let scroll = ScrollHandle::new();
            let page = cx.update(|cx| {
                let songs: Vec<Track> = (10..40).map(|n| track(&format!("{n}"), "Aru", "Harbour")).collect();
                session.update(cx, |session, _| {
                    session.library = Library::build(songs);
                    session.queue = [0, 1].map(|place: usize| session.library.tracks[place].clone().into()).to_vec();
                });
                let hub = Hub { session: session.clone(), shell: WeakEntity::new_invalid(), over: Rc::default() };
                let bounds = Bounds::new(point(px(0.), px(0.)), size(px(360.), px(400.)));
                let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
                let scroll = scroll.clone();
                cx.open_window(options, move |_, cx| cx.new(|_| Page { hub, list: Rc::new((0..30).collect()), scroll }))
            });
            let window: AnyWindowHandle = page.await.unwrap().into();
            let seen = |cx: &mut AsyncApp| {
                session.read_with(cx, |session, _| {
                    let queue: Vec<String> = session.queue.iter().map(|song| song.title.clone()).collect();
                    (queue.join(" "), session.collections.liked.len(), session.at, session.song_no)
                })
            };
            let before = seen(cx);
            let right = [(60., 150.), (90., 150.), (160., 152.), (230., 153.)];
            let left = right.map(|(x, y)| (300. - x, y));
            finger(window, &right, true, cx);
            assert_eq!(seen(cx), before, "nothing is set");

            session.update(cx, |session, cx| {
                session.change_own(|own| [own.row_swipe_right, own.row_swipe_left] = WAYS, cx);
            });
            finger(window, &right, true, cx);
            assert_eq!(seen(cx).0, "10 12 11");
            let said = session.read_with(cx, |session, _| session.notice.as_ref().map(|notice| notice.text.to_string()));
            assert_eq!(said.as_deref(), Some("Plays next"));
            settle(window, cx).await;
            finger(window, &left, true, cx);
            assert_eq!((seen(cx).0.as_str(), seen(cx).1), ("10 12 11", 1));
            settle(window, cx).await;
            // Far enough, but the phone takes the finger for something else.
            finger(window, &right, false, cx);
            touch(window, TouchPhase::Cancelled, right[3], cx);
            assert_eq!(seen(cx).0, "10 12 11");
            settle(window, cx).await;
            // Too short, from the phone's own edge, and slantwise.
            finger(window, &right[..3], true, cx);
            settle(window, cx).await;
            finger(window, &right.map(|(x, y)| (x - 50., y)), true, cx);
            assert_eq!(f32::from(scroll.offset().y), 0.);
            finger(window, &[(60., 250.), (100., 200.), (150., 140.), (230., 60.)], true, cx);
            assert!(f32::from(scroll.offset().y) < -100., "it scrolled: {:?}", scroll.offset());
            assert_eq!((seen(cx).0.as_str(), seen(cx).1, seen(cx).3), ("10 12 11", 1, before.3));

            // A tap plays, and what a finger does that rests is no tap.
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            finger(window, &[(100., 150.)], false, cx);
            cx.background_executor().timer(Duration::from_millis(900)).await;
            touch(window, TouchPhase::Ended, (100., 150.), cx);
            assert_eq!(seen(cx).3, before.3, "the menu opens");
            finger(window, &[(100., 150.)], true, cx);
            assert!(seen(cx).3 > before.3);
        });
    }
}

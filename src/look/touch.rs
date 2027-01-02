//! What a finger does besides tapping and scrolling: it takes hold of a thing
//! and moves it.
//!
//! GPUI offers every finger that comes down to whoever wants to follow it
//! (`TouchDragEvent`). Whoever takes it keeps it from scrolling and from
//! being a tap. A mouse does the same here, for the computer. One that rests
//! is `parts::long_press`.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

/// What the finger that has hold of something does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Down,
    Moved,
    /// Let go: what it did counts.
    Up,
    /// Taken away by the system, for a call say: nothing it did counts.
    Lost,
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    /// Told from another finger by where it came down.
    Finger(Point<Pixels>),
    Mouse,
}

/// Who has hold of something. The view keeps it, since what it draws is made
/// anew with each frame.
#[derive(Clone, Default)]
pub struct Grasp(Rc<Cell<Option<Who>>>);

impl Grasp {
    /// Whatever the finger still does is no longer followed.
    pub fn let_go(&self) {
        self.0.set(None);
    }
}

/// A layer to lay over something that a finger takes hold of. `takes` says
/// whether it does at that point, `on` is told all it does from then on, also
/// where it leaves the layer.
pub fn held(
    grasp: &Grasp,
    takes: impl Fn(Point<Pixels>, Bounds<Pixels>) -> bool + 'static,
    on: impl Fn(Hold, Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let grasp = grasp.0.clone();
    let listen = move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, _: &mut App| {
        let (takes, on) = (Rc::new(takes), Rc::new(on));
        window.on_mouse_event({
            let (grasp, hitbox, takes, on) = (grasp.clone(), hitbox.clone(), takes.clone(), on.clone());
            move |event: &TouchDragEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                if event.phase == TouchPhase::Started {
                    // One whose end was never told, because this was not
                    // drawn any more, ends when another begins.
                    if grasp.take().is_some() {
                        on(Hold::Lost, event.position, bounds, window, cx);
                    }
                    if window.default_prevented() || !hitbox.is_hovered(window) || !takes(event.position, bounds) {
                        return;
                    }
                    window.prevent_default();
                    grasp.set(Some(Who::Finger(event.start_position)));
                }
                if grasp.get() != Some(Who::Finger(event.start_position)) {
                    return;
                }
                cx.stop_propagation();
                let hold = match event.phase {
                    TouchPhase::Started => Hold::Down,
                    TouchPhase::Moved => Hold::Moved,
                    TouchPhase::Ended => Hold::Up,
                    TouchPhase::Cancelled => Hold::Lost,
                };
                if matches!(hold, Hold::Up | Hold::Lost) {
                    grasp.set(None);
                }
                on(hold, event.position, bounds, window, cx);
            }
        });
        window.on_mouse_event({
            let (grasp, on) = (grasp.clone(), on.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                let ours = phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window);
                if ours && takes(event.position, bounds) {
                    cx.stop_propagation();
                    grasp.set(Some(Who::Mouse));
                    on(Hold::Down, event.position, bounds, window, cx);
                }
            }
        });
        window.on_mouse_event({
            let (grasp, on) = (grasp.clone(), on.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.bubble() && grasp.get() == Some(Who::Mouse) {
                    on(Hold::Moved, event.position, bounds, window, cx);
                }
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() && grasp.get() == Some(Who::Mouse) {
                grasp.set(None);
                on(Hold::Up, event.position, bounds, window, cx);
            }
        });
    };
    canvas(|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal), listen)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// A layer to lay over a button that does more for as long as a finger rests
/// on it, or the mouse's other button. `starts` says whether it does: if not,
/// the finger has only tapped the button once it is lifted. `ends` is told
/// when it is lifted, goes off the button, or is taken away by the system.
/// Each button has a `grasp` of its own: to another one the finger is off it.
pub fn rests(
    grasp: &Grasp,
    starts: impl Fn(&mut App) -> bool + 'static,
    ends: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    /// A thumb that rests is not still.
    const NEAR: Pixels = px(24.);
    let grasp = grasp.0.clone();
    let listen = move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, _: &mut App| {
        let (starts, ends) = (Rc::new(starts), Rc::new(ends));
        let left = move |at: Point<Pixels>| !bounds.dilate(NEAR).contains(&at);
        window.on_mouse_event({
            let (grasp, hitbox, starts, ends) = (grasp.clone(), hitbox.clone(), starts.clone(), ends.clone());
            move |event: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let finger = Some(Who::Finger(event.start_position));
                if event.phase == TouchPhase::Started {
                    if !window.default_prevented() && hitbox.is_hovered(window) && starts(cx) {
                        window.prevent_default();
                        cx.stop_propagation();
                        grasp.set(finger);
                    }
                } else if grasp.get() == finger && (event.phase != TouchPhase::Moved || left(event.position)) {
                    grasp.set(None);
                    ends(cx);
                }
            }
        });
        window.on_mouse_event({
            let (grasp, starts) = (grasp.clone(), starts.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                let ours = phase.bubble() && event.button == MouseButton::Right && hitbox.is_hovered(window);
                if ours && starts(cx) {
                    cx.stop_propagation();
                    grasp.set(Some(Who::Mouse));
                }
            }
        });
        let over = move |cx: &mut App| {
            if grasp.get() == Some(Who::Mouse) {
                grasp.set(None);
                ends(cx);
            }
        };
        window.on_mouse_event({
            let over = over.clone();
            move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() && left(event.position) {
                    over(cx);
                }
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() && event.button == MouseButton::Right {
                over(cx);
            }
        });
    };
    canvas(|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal), listen)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Way {
    /// A finger moves, and it is not clear yet which way.
    Open,
    Across,
    /// Not for us: it scrolls the list.
    #[default]
    Along,
    /// It went across and is done with. The rest of its way is nobody's.
    Over,
}

/// The mouse with its button down.
#[derive(Clone, Copy)]
struct Pressed {
    start: Point<Pixels>,
    last: Pixels,
    /// It went far enough across to be no click any more.
    pulls: bool,
}

/// A finger that goes across a list. The view keeps it, like a `Grasp`.
#[derive(Clone, Default)]
pub struct Aside {
    way: Rc<Cell<Way>>,
    mouse: Rc<Cell<Option<Pressed>>>,
}

impl Aside {
    /// Whatever the finger still does is no longer followed.
    pub fn let_go(&self) {
        if self.way.get() == Way::Across {
            self.way.set(Way::Over);
        }
        self.mouse.set(None);
    }
}

/// What a finger does to a row it pulls to the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    /// It went on across by so much.
    By(f32),
    LetGo,
    /// The phone took the finger for something else, such as its own gestures.
    /// Nothing was meant by it.
    Broken,
}

/// Which way a finger goes that has just begun to move. Where that is not
/// clear it scrolls.
fn way_of(delta: Point<Pixels>) -> Way {
    if delta.x.abs() > delta.y.abs() { Way::Across } else { Way::Along }
}

/// A layer to lay over a list whose rows can be pulled to the side. `on` is
/// told where the finger came down, and by how much it went on across, or
/// `None` once it lets go. A list would scroll by such a pan, so it is taken
/// before the list hears of it.
pub fn pulled(
    aside: &Aside,
    on: impl Fn(Option<f32>, Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on = move |pull, at, bounds, window: &mut Window, cx: &mut App| {
        let by = if let Pull::By(by) = pull { Some(by) } else { None };
        on(by, at, bounds, window, cx)
    };
    pulled_from(aside, |_, _| true, on)
}

/// The same where it `takes` only a finger that came down at certain places,
/// and `on` is told whether it was lifted or taken away.
pub fn pulled_from(
    aside: &Aside,
    takes: impl Fn(Point<Pixels>, &Window) -> bool + 'static,
    on: impl Fn(Pull, Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let Aside { way, mouse } = aside.clone();
    let listen = move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, _: &mut App| {
        let (takes, on) = (Rc::new(takes), Rc::new(on));
        window.on_mouse_event({
            let (takes, on, hitbox) = (takes.clone(), on.clone(), hitbox.clone());
            move |event: &ScrollEvent, phase, window, cx| {
                if !phase.capture() || event.source != ScrollSource::Touch {
                    return;
                }
                if event.touch_phase == TouchPhase::Started {
                    way.set(if hitbox.is_hovered(window) && takes(event.position, window) { Way::Open } else { Way::Along });
                }
                let delta = event.delta.pixel_delta(px(20.));
                if way.get() == Way::Open && delta != Point::default() {
                    way.set(way_of(delta));
                }
                if !matches!(way.get(), Way::Across | Way::Over) {
                    return;
                }
                cx.stop_propagation();
                if way.get() == Way::Over {
                    return;
                }
                let pull = match event.touch_phase {
                    TouchPhase::Started | TouchPhase::Moved => Pull::By(f32::from(delta.x)),
                    // What it would glide on from here is swallowed.
                    ended => {
                        way.set(Way::Over);
                        if ended == TouchPhase::Ended { Pull::LetGo } else { Pull::Broken }
                    }
                };
                on(pull, event.position, bounds, window, cx);
            }
        });
        // The same with a mouse, for the computer.
        window.on_mouse_event({
            let mouse = mouse.clone();
            move |event: &MouseDownEvent, phase, window, _| {
                let ours = phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window);
                if ours && takes(event.position, window) {
                    mouse.set(Some(Pressed { start: event.position, last: event.position.x, pulls: false }));
                }
            }
        });
        window.on_mouse_event({
            let (mouse, on) = (mouse.clone(), on.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                let pressed = mouse.get().filter(|_| phase.capture() && event.dragging());
                let Some(Pressed { start, last, pulls }) = pressed else { return };
                let away = event.position - start;
                if pulls || (away.x.abs() > px(8.) && away.x.abs() > away.y.abs()) {
                    mouse.set(Some(Pressed { start, last: event.position.x, pulls: true }));
                    on(Pull::By(f32::from(event.position.x - last)), start, bounds, window, cx);
                }
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if !phase.capture() || event.button != MouseButton::Left {
                return;
            }
            if let Some(Pressed { start, pulls: true, .. }) = mouse.take() {
                // Or it would count as a tap as well.
                cx.stop_propagation();
                on(Pull::LetGo, start, bounds, window, cx);
            }
        });
    };
    canvas(|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal), listen)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

#[cfg(test)]
mod tests {
    use super::{Way, way_of};
    use gpui_kit::{point, px};

    #[test]
    fn a_finger_that_goes_slantwise_scrolls() {
        let way = |x: f32, y: f32| way_of(point(px(x), px(y)));
        assert!(way(9., 9.) == Way::Along && way(-9., 9.) == Way::Along && way(3., -9.) == Way::Along);
        assert!(way(9., 4.) == Way::Across && way(-9., -4.) == Way::Across);
    }
}

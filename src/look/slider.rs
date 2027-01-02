//! A bar to set an amount with. It is moved by a finger that goes along it,
//! and with it what is set, before the finger is lifted. One that goes up or
//! down scrolls the page as it would anywhere else.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::material::Palette;
use super::parts;
use super::touch::{Aside, Pull, pulled};

/// The finger on a bar, and where it has got to.
#[derive(Clone, Default)]
struct Grip {
    aside: Aside,
    at: Rc<Cell<Option<f32>>>,
}

/// Who has hold of which bar. A page keeps one for all it has.
#[derive(Clone, Default)]
pub struct Grips(Rc<RefCell<HashMap<&'static str, Grip>>>);

impl Grips {
    fn of(&self, id: &'static str) -> Grip {
        self.0.borrow_mut().entry(id).or_default().clone()
    }
}

/// What a bar goes from and to, and in what steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub from: f32,
    pub to: f32,
    pub step: f32,
}

impl Scale {
    pub const fn new(from: f32, to: f32, step: f32) -> Self {
        Self { from, to, step }
    }

    /// How far along the bar `value` stands, 0..=1.
    pub fn part(&self, value: f32) -> f32 {
        ((value - self.from) / (self.to - self.from)).clamp(0., 1.)
    }

    /// The step nearest to a place on the bar.
    pub fn value(&self, part: f32) -> f32 {
        let steps = ((self.to - self.from) / self.step * part.clamp(0., 1.)).round();
        (self.from + steps * self.step).clamp(self.from.min(self.to), self.from.max(self.to))
    }
}

/// The bar without words. `on` gets the value, and whether the finger was
/// lifted.
pub fn bar(
    id: &'static str,
    grips: &Grips,
    scale: Scale,
    value: f32,
    p: Palette,
    on: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    const THUMB: f32 = 4.;
    let part = scale.part(value);
    // From its middle, where that is what stands for nothing.
    let zero = scale.part(0f32.clamp(scale.from.min(scale.to), scale.from.max(scale.to)));
    let on = Rc::new(on);
    let place = move |x: f32, bounds: Bounds<Pixels>| {
        scale.value((x - f32::from(bounds.left())) / f32::from(bounds.size.width).max(1.))
    };
    let Grip { aside, at } = grips.of(id);
    let pulls = pulled(&aside, {
        let on = on.clone();
        move |pull, start, bounds, window, cx| match pull {
            Pull::By(by) => {
                let x = at.get().unwrap_or(f32::from(start.x)) + by;
                at.set(Some(x));
                on(place(x, bounds), false, window, cx);
            }
            // What it is set to was heard already, so that stays either way.
            Pull::LetGo | Pull::Broken => {
                let value = at.take().map_or(value, |x| place(x, bounds));
                on(value, true, window, cx);
            }
        }
    });
    let whole: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let seen = whole.clone();
    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(32.))
        .on_click(move |event, window, cx| on(place(f32::from(event.position().x), whole.get()), true, window, cx))
        .child(
            canvas(
                move |bounds, _, _| seen.set(bounds),
                move |bounds, _, window, _| {
                    let (left, wide) = (bounds.origin.x, f32::from(bounds.size.width));
                    let middle = bounds.origin.y + bounds.size.height / 2.;
                    let line = |from: f32, to: f32, colour: Hsla, window: &mut Window| {
                        if to > from {
                            let line = Bounds::new(point(left + px(from), middle - px(2.)), size(px(to - from), px(4.)));
                            window.paint_quad(fill(line, colour).corner_radii(px(2.)));
                        }
                    };
                    let (at, zero) = (part * (wide - THUMB), zero * (wide - THUMB));
                    line(0., wide, p.surface_container_highest, window);
                    line(zero.min(at), zero.max(at) + THUMB, p.primary, window);
                    let thumb = Bounds::new(point(left + px(at), middle - px(10.)), size(px(THUMB), px(20.)));
                    window.paint_quad(fill(thumb, p.primary).corner_radii(px(2.)));
                },
            )
            .size_full(),
        )
        .child(pulls)
}

/// A bar under its name, with what it is set to on the right.
pub fn slider(
    id: &'static str,
    label: impl Into<SharedString>,
    said: impl Into<SharedString>,
    grips: &Grips,
    scale: Scale,
    value: f32,
    p: Palette,
    on: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> Div {
    headed(label, parts::quiet(said, p).flex_none(), bar(id, grips, scale, value, p, on))
}

/// The same with a usual value, which a tap on what it is set to brings back.
pub fn slider_to_usual(
    id: &'static str,
    (label, said): (&'static str, SharedString),
    grips: &Grips,
    scale: Scale,
    (value, usual): (f32, f32),
    p: Palette,
    on: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> Div {
    let on = Rc::new(on);
    let back = on.clone();
    // Higher than its words are, for a finger.
    let said = parts::quiet(said, p)
        .id((id, 1usize))
        .flex_none()
        .pl(px(24.))
        .py(px(10.))
        .my(px(-10.))
        .active(|said| said.opacity(0.6))
        .on_click(move |_, window, cx| back(usual, true, window, cx));
    headed(label, said, bar(id, grips, scale, value, p, move |value, lifted, window, cx| on(value, lifted, window, cx)))
}

fn headed(label: impl Into<SharedString>, said: impl IntoElement, bar: Stateful<Div>) -> Div {
    v_flex()
        .py(px(4.))
        .child(
            h_flex()
                .justify_between()
                .gap_3()
                .child(div().min_w_0().child(label.into()))
                .child(said),
        )
        .child(bar)
}

#[cfg(test)]
mod tests {
    use super::Scale;

    #[test]
    fn a_finger_sets_the_nearest_step() {
        let volume = Scale::new(-12., 12., 0.5);
        assert_eq!(volume.value(0.5), 0.);
        assert_eq!(volume.value(0.51), 0.);
        assert_eq!(volume.value(0.53), 0.5);
        assert_eq!((volume.value(-1.), volume.value(2.)), (-12., 12.));
        assert_eq!((volume.part(-12.), volume.part(0.), volume.part(20.)), (0., 0.5, 1.));
    }

    #[test]
    fn every_step_is_where_it_says() {
        let share = Scale::new(50., 150., 5.);
        for step in 0..=20 {
            let value = 50. + step as f32 * 5.;
            assert_eq!(share.value(share.part(value)), value);
        }
    }
}

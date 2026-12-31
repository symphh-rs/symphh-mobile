//! The field that something is searched with.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::material::Palette;
use super::{parts, typing};

/// `on_return` when the keyboard's button for being done is pressed, and
/// `on_clear` when all that was typed is taken away.
pub fn search(
    id: &'static str,
    input: &Entity<InputState>,
    p: Palette,
    on_return: impl Fn(&mut Window, &mut App) + 'static,
    on_clear: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let typed = !input.read(cx).value().is_empty();
    let (whole, clear) = (input.clone(), input.clone());
    h_flex()
        .id(id)
        .flex_none()
        .mx(px(12.))
        .h(px(48.))
        .pl(px(16.))
        .rounded_full()
        .bg(p.surface_container_high)
        // The icon and the ends are part of the field too.
        .on_click(move |_, window, cx| whole.update(cx, |input, cx| input.focus(window, cx)))
        .child(parts::icon(Lucide::Search, 18., p.on_surface_variant))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .pl(px(10.))
                .child(Input::new(input).appearance(false).px_0().text_size(px(14.5)).text_color(p.on_surface))
                .child(typing::listen_for_return(input, input.focus_handle(cx), Rc::new(on_return))),
        )
        .when(typed, |field| {
            field.child(parts::icon_button("clear", Lucide::X, p.on_surface_variant, p).on_click(move |_, window, cx| {
                cx.stop_propagation();
                clear.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                    input.focus(window, cx);
                });
                on_clear(window, cx);
            }))
        })
        .when(!typed, |field| field.pr(px(16.)))
}

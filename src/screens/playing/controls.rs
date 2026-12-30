//! What the four of them share: the seek bar, the buttons under it, and what
//! stands at the top.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::Repeat;
use symphh_engine::library::format_time;

use super::NowPlaying;
use crate::look::material::Palette;
use crate::look::touch::{Hold, held};
use crate::look::{parts, seek};

/// Room at the sides of the cover, the seek bar and the buttons.
pub const SIDE: Pixels = px(28.);

/// The colour of something that is on or off. The theme's colour can be as
/// light as its grey, so the grey steps back a little.
pub fn lit(on: bool, p: Palette) -> Hsla {
    if on { p.primary } else { p.on_surface_variant.opacity(0.75) }
}

impl NowPlaying {
    /// The row at the top of Lyrics and Queue.
    pub(super) fn head(&self) -> Div {
        h_flex().flex_none().w_full().h(super::HEAD).px(px(6.)).gap_1()
    }

    /// The arrow that puts the whole of it away.
    pub(super) fn draw_close(&self, p: Palette) -> Stateful<Div> {
        let hub = self.hub.clone();
        parts::icon_button("close", Lucide::ChevronDown, p.on_surface_variant, p)
            .on_click(move |_, window, cx| hub.now_playing(false, window, cx))
    }

    /// Where the song is, or where a finger holds the seek bar: the part of
    /// it, and the second.
    fn reached(&self, cx: &App) -> (f32, f32) {
        let session = self.hub.session.read(cx);
        let length = session.length();
        match self.scrub {
            Some(part) => (part, part * length),
            None if length > 0. => ((session.position() / length).clamp(0., 1.), session.position()),
            None => (0., session.position()),
        }
    }

    /// The wavy bar. It is thin, so a finger can take hold of it from some
    /// way above and, over the times, below.
    pub(super) fn draw_seek(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        const BESIDE: Pixels = px(8.);
        let wave = self.tide.wave(self.reached(cx).0, p.outline_variant);
        let view = cx.entity().downgrade();
        let hold = held(&self.seek_grasp, |_, _| true, move |hold, at, bounds, _, cx| {
            let part = seek::part_at(
                f32::from(at.x),
                f32::from(bounds.left() + BESIDE),
                f32::from(bounds.size.width - BESIDE * 2.),
            );
            view.update(cx, |this, cx| this.scrubbed(hold, part, cx)).ok();
        });
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(seek::BAR)
            .child(canvas(|_, _, _| (), move |bounds, _, window, _| wave.paint(bounds, window)).size_full())
            .child(div().absolute().top(px(-10.)).h(parts::TOUCH).left(-BESIDE).right(-BESIDE).child(hold))
    }

    fn scrubbed(&mut self, hold: Hold, part: f32, cx: &mut Context<Self>) {
        match hold {
            Hold::Down => self.scrub = Some(part),
            // Gone when another song began under the finger.
            Hold::Moved => self.scrub = self.scrub.and(Some(part)),
            Hold::Up => {
                if self.scrub.take().is_some() {
                    self.hub.session.update(cx, |session, cx| session.seek(part * session.length(), cx));
                }
            }
            Hold::Lost => self.scrub = None,
        }
        cx.notify();
    }

    pub(super) fn draw_times(&self, p: Palette, cx: &App) -> Div {
        let time = |secs: f32| div().child(format_time(secs as u32));
        h_flex()
            .flex_none()
            .w_full()
            .h(px(16.))
            .mt(px(2.))
            .justify_between()
            .text_size(px(12.))
            .text_color(p.on_surface_variant)
            .child(time(self.reached(cx).1))
            .child(time(self.hub.session.read(cx).length()))
    }

    /// Shuffle, back, play, on, repeat. `small` under Lyrics and Queue.
    pub(super) fn draw_buttons(&self, small: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let (icon, round, wide, high) = if small { (19., 42., 70., 46.) } else { (22., 52., 92., 62.) };
        let state = if session.is_going() { Lucide::Pause } else { Lucide::Play };
        let (shuffle, repeat) = (session.shuffle, session.repeat());
        let side = |id: &'static str, name: Lucide, on: bool| {
            div()
                .id(id)
                .flex_none()
                .size(parts::TOUCH)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .active(move |style| style.bg(p.pressed()))
                .child(parts::icon(name, icon, lit(on, p)))
        };
        let skip = |id: &'static str, name: Lucide| {
            div()
                .id(id)
                .flex_none()
                .size(px(round).max(parts::TOUCH))
                .flex()
                .items_center()
                .justify_center()
                .active(|style| style.opacity(0.7))
                .child(
                    div()
                        .size(px(round))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(p.surface_container_highest)
                        .child(parts::icon(name, icon, p.on_surface)),
                )
        };
        h_flex()
            .flex_none()
            .w_full()
            .h(px(high))
            .justify_between()
            .child(side("shuffle", Lucide::Shuffle, shuffle).ml(px(-6.)).on_click(cx.listener(|this, _, _, cx| {
                this.hub.session.update(cx, |session, cx| session.toggle_shuffle(cx));
            })))
            .child(skip("previous", Lucide::SkipBack).on_click(cx.listener(|this, _, _, cx| {
                this.hub.session.update(cx, |session, cx| session.previous(cx));
            })))
            .child(
                div()
                    .id("play")
                    .flex_none()
                    .w(px(wide))
                    .h(px(high))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(p.primary)
                    .active(|style| style.opacity(0.8))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hub.session.update(cx, |session, cx| session.toggle(cx));
                    }))
                    .child(parts::icon(state, if small { 21. } else { 26. }, p.on_primary)),
            )
            .child(skip("next", Lucide::SkipForward).on_click(cx.listener(|this, _, _, cx| {
                this.hub.session.update(cx, |session, cx| session.next(cx));
            })))
            .child(
                side("repeat", if repeat == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat }, repeat != Repeat::Off)
                    .mr(px(-6.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hub.session.update(cx, |session, cx| session.cycle_repeat(cx));
                    })),
            )
    }

    /// The seek bar and the buttons, small, for under Lyrics and Queue.
    pub(super) fn draw_small_controls(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_none()
            .w_full()
            .px(SIDE)
            .pt(px(8.))
            .child(self.draw_seek(p, cx))
            .child(self.draw_buttons(true, p, cx).mt(px(14.)))
    }
}

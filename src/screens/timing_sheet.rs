//! Moving the lyrics so that they fit the song, in a sheet that leaves the
//! lines over it free: the line that is heard can be tapped there.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::LyricsTiming;

use super::Hub;
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::slider::{self, Grips, Scale};

/// How high the sheet is over what the phone keeps at the bottom.
pub const HIGH: Pixels = px(368.);

const DELAY: Scale = Scale::new(-LyricsTiming::DELAY_MOST, LyricsTiming::DELAY_MOST, 0.1);
const SPEED: Scale = Scale::new(LyricsTiming::SPEED_LEAST, LyricsTiming::SPEED_MOST, 0.01);
/// How far the button goes back in the song, to hear a line again.
const AGAIN: f32 = 5.;

pub struct TimingSheet {
    hub: Hub,
    grips: Grips,
}

impl TimingSheet {
    pub fn new(hub: Hub, cx: &mut Context<Self>) -> Self {
        cx.observe(&hub.session, |_, _, cx| cx.notify()).detach();
        Self { hub, grips: Grips::default() }
    }

    fn time(&self, timing: LyricsTiming, save: bool, cx: &mut App) {
        self.hub.session.update(cx, |session, cx| session.time_lyrics(timing, save, cx));
    }

    /// A small button that moves the lyrics by a step.
    fn step(&self, label: &'static str, by: fn(&mut LyricsTiming), p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(label)
            .flex_none()
            .w(px(47.))
            .h(px(38.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(14.))
            .bg(p.surface_container_highest)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .active(|button| button.opacity(0.7))
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut timing = this.hub.session.read(cx).lyric_timing;
                by(&mut timing);
                this.time(timing, true, cx);
            }))
            .child(label)
    }

    /// What is set and what it does, over the bar with its buttons.
    fn part(&self, name: &'static str, said: String, does: String, p: Palette) -> Div {
        v_flex()
            .child(
                h_flex().justify_between().font_weight(FontWeight::MEDIUM).text_size(px(15.)).child(name).child(
                    div().text_color(p.primary).child(said),
                ),
            )
            .child(parts::quiet(does, p).text_size(px(12.5)).pb(px(4.)))
    }
}

impl Render for TimingSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut p = cx.m3();
        if p.surface_container == p.surface {
            // In the black theme the sheet has the colour that tracks have.
            p.surface_container_high = p.surface_container_highest;
        }
        let session = self.hub.session.read(cx);
        let (timing, timed, goes) = (session.lyric_timing, session.lyrics_timed(), session.is_going());
        let said = if timed { "Tap the line you hear, or move them here." } else { "These lyrics have no times to move." };
        let bar = |id: &'static str, scale: Scale, value: f32, set: fn(&mut LyricsTiming, f32)| {
            let session = self.hub.session.clone();
            slider::bar(id, &self.grips, scale, value, p, move |value, lifted, _, cx| {
                session.update(cx, |session, cx| {
                    let mut timing = session.lyric_timing;
                    set(&mut timing, value);
                    session.time_lyrics(timing, lifted, cx);
                });
            })
            .flex_1()
            .min_w_0()
        };
        let delay = h_flex()
            .gap(px(6.))
            .child(self.step("−0.5", |timing| timing.delay -= 0.5, p, cx))
            .child(self.step("−0.1", |timing| timing.delay -= 0.1, p, cx))
            .child(bar("lyrics-delay", DELAY, timing.delay, |timing, to| timing.delay = to))
            .child(self.step("+0.1", |timing| timing.delay += 0.1, p, cx))
            .child(self.step("+0.5", |timing| timing.delay += 0.5, p, cx));
        let speed = h_flex()
            .gap(px(6.))
            .child(self.step("−1%", |timing| timing.speed -= 0.01, p, cx))
            .child(bar("lyrics-speed", SPEED, timing.speed, |timing, to| timing.speed = to))
            .child(self.step("+1%", |timing| timing.speed += 0.01, p, cx));
        v_flex()
            .size_full()
            .px(SIDE)
            .child(
                h_flex()
                    .flex_none()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(parts::headline("Lyrics timing", 21.))
                            .child(parts::quiet(said, p).truncate()),
                    )
                    .child(parts::icon_button("again", Lucide::RotateCcw, p.on_surface, p).on_click(cx.listener(|this, _, _, cx| {
                        this.hub.session.update(cx, |session, cx| session.jump(-AGAIN, cx));
                    })))
                    .child(
                        parts::icon_button("timing-play", if goes { Lucide::Pause } else { Lucide::Play }, p.on_primary, p)
                            .bg(p.primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.hub.session.update(cx, |session, cx| session.toggle(cx));
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .gap(px(12.))
                    .when(!timed, |all| all.opacity(0.4))
                    .child(v_flex().child(self.part("Delay", timing.delay_label(), timing.delay_hint(), p)).child(delay))
                    .child(v_flex().child(self.part("Speed", timing.speed_label(), timing.speed_hint().into(), p)).child(speed)),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(10.))
                    .child(parts::pill("timing-reset", None, "Reset", false, p).on_click(cx.listener(|this, _, _, cx| {
                        this.time(LyricsTiming::default(), true, cx);
                    })))
                    .child(parts::pill("timing-done", None, "Done", true, p).on_click({
                        let hub = self.hub.clone();
                        move |_, _, cx| hub.close_sheet(cx)
                    })),
            )
    }
}

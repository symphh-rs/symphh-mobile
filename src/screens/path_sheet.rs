//! The sound path: what a song goes through from its file to the headphones,
//! step by step, as it is just now.

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::audio_info::{self, Stage};

use super::settings::Group;
use super::{Hub, Page};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};

/// How often it is looked at again.
const EVERY: Duration = Duration::from_millis(500);
/// How soon there has to be something to show, when there is anything.
const SOON: Duration = Duration::from_millis(700);

pub struct PathSheet {
    hub: Hub,
    opened: Instant,
    _looks: Task<()>,
}

impl PathSheet {
    pub fn new(hub: Hub, cx: &mut Context<Self>) -> Self {
        hub.session.read(cx).inspect_sound(true);
        cx.observe(&hub.session, |_, _, cx| cx.notify()).detach();
        cx.on_release(|this, cx| this.hub.session.read(cx).inspect_sound(false)).detach();
        let looks = cx.spawn(async move |this, cx| {
            // The first time sooner: until then there is nothing to show.
            let mut wait = Duration::from_millis(60);
            loop {
                cx.background_executor().timer(wait).await;
                let seen = this.update(cx, |this, cx| {
                    cx.notify();
                    this.hub.session.read(cx).sound_path().is_some()
                });
                match seen {
                    Ok(seen) => wait = if seen { EVERY } else { Duration::from_millis(60) },
                    Err(_) => break,
                }
            }
        });
        Self { hub, opened: Instant::now(), _looks: looks }
    }

    /// One step: its sign with the line on to the next, and what it does.
    fn draw_stage(&self, n: usize, stage: Stage, p: Palette) -> Stateful<Div> {
        const SIGNS: [Lucide; 5] =
            [Lucide::FileMusic, Lucide::SlidersHorizontal, Lucide::AudioWaveform, Lucide::Volume2, Lucide::Headphones];
        const SIGN: Pixels = px(42.);
        let leads = match n {
            1 => Some(Group::Equaliser),
            2 => Some(Group::Resampling),
            3 => Some(Group::Sound),
            _ => None,
        };
        let faint = if stage.dim { 0.5 } else { 1. };
        let (back, front) = match stage.dim {
            true => (p.surface_container_highest, p.on_surface_variant),
            false => (p.secondary_container, p.on_secondary_container),
        };
        let line = |line: audio_info::Line| {
            h_flex()
                .items_start()
                .justify_between()
                .gap(px(16.))
                .text_size(px(13.))
                .line_height(px(20.))
                .opacity(if line.dim && !stage.dim { 0.55 } else { 1. })
                .child(div().flex_none().text_color(p.on_surface_variant).child(line.name))
                .child(div().min_w_0().text_right().child(slashed(&line.value)))
        };
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .pb(px(20.))
            .opacity(faint)
            .child(
                h_flex()
                    .justify_between()
                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(p.primary).child(stage.name))
                    .when(leads.is_some(), |name| name.child(parts::icon(Lucide::ChevronRight, 18., p.on_surface_variant))),
            )
            .child(div().text_size(px(16.5)).line_height(px(23.)).font_weight(FontWeight::MEDIUM).child(slashed(&stage.value)))
            .children(stage.hint.map(|hint| parts::quiet(slashed(&hint), p).text_size(px(12.5)).line_height(px(18.))))
            .child(v_flex().pt(px(5.)).children(stage.lines.into_iter().map(line)));
        let hub = self.hub.clone();
        div()
            .id(("stage", n))
            .flex()
            .w_full()
            .gap(px(14.))
            .child(
                v_flex()
                    .flex_none()
                    .items_center()
                    .child(
                        div().flex_none().size(SIGN).rounded_full().flex().items_center().justify_center().bg(back).child(
                            parts::icon(SIGNS[n], 20., front),
                        ),
                    )
                    .when(n + 1 < SIGNS.len(), |all| all.child(div().flex_1().w(px(2.)).my(px(3.)).rounded_full().bg(p.outline_variant))),
            )
            .child(words)
            .when_some(leads, |stage, group| {
                stage
                    .active(|stage| stage.opacity(0.7))
                    .on_click(move |_, window, cx| hub.open(Page::Setting(group), window, cx))
            })
    }
}

impl Render for PathSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let head = parts::headline("Sound path", 23.);
        let all = v_flex().px(SIDE).pb(px(6.));
        let Some(report) = self.hub.session.read(cx).sound_path() else {
            let waits = self.opened.elapsed() < SOON;
            let said = if waits { "" } else { "Play a song to see what happens to its sound." };
            return all.child(head).child(parts::quiet(said, p).h(px(90.)).pt(px(4.)));
        };
        let changed = audio_info::last_line(&report.changed);
        let stages: Vec<_> = report.stages.into_iter().enumerate().map(|(n, stage)| self.draw_stage(n, stage, p)).collect();
        all.child(head).child(parts::quiet(changed, p).pt(px(2.)).pb(px(18.)).line_height(relative(1.4))).children(stages)
    }
}

/// The engine puts a dot between two facts. Here it is as everywhere in the
/// app.
fn slashed(text: &str) -> String {
    text.replace(" · ", super::lists::BETWEEN)
}

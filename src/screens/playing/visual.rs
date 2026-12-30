//! Now playing: Visualiser. The sound as a ring round the cover, over the
//! same cover blurred until only its colours are left. It is dark in either
//! theme. A tap leaves the ring alone on the screen, another brings the rest
//! back.

use std::f32::consts::TAU;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::visualizer::Analyzer;

use super::NowPlaying;
use crate::look::backdrop::{self, Mood};
use crate::look::material::{Palette, as_seen, theme_colours};
use crate::look::parts;
use crate::look::ring::{Ring, cover_radius};
use crate::look::seek::{Ink, settled};
use crate::session::Session;

/// How many pitches the ring is made of.
const PITCHES: usize = 48;
/// How large the ring may get at most, as a share of the screen's width.
const RING: f32 = 330. / 360.;
/// How far down its middle is, as a share of the height.
const MIDDLE: f32 = 0.47;

pub struct VisualPane {
    analyzer: Analyzer,
    turn: f32,
    /// The cover the backdrop was made of, or is being made of.
    cover: Option<PathBuf>,
    backdrop: Option<Arc<RenderImage>>,
    /// The one before it, still there while the new one fades in.
    before: Option<Arc<RenderImage>>,
    /// How much of the new one shows.
    fade: f32,
    making: Option<Task<()>>,
    /// Only the ring shows.
    bare: bool,
}

impl VisualPane {
    pub fn new() -> Self {
        let mut analyzer = Analyzer::new(PITCHES);
        // The smoothing that suits bars makes a ring look slow.
        analyzer.set_quick(true);
        Self { analyzer, turn: 0., cover: None, backdrop: None, before: None, fade: 1., making: None, bare: false }
    }

    pub fn opened(&mut self) {
        self.bare = false;
    }

    /// Whether only the ring shows, without the names and the switcher.
    pub fn is_bare(&self) -> bool {
        self.bare
    }

    /// How lively the music is, 0..=1.
    pub fn energy(&self) -> f32 {
        let levels = self.analyzer.levels();
        levels.iter().sum::<f32>() / levels.len().max(1) as f32
    }

    /// Listen to what plays and move on by `seconds`. True while something
    /// moves though no music plays.
    pub fn step(&mut self, session: &Session, seconds: f32) -> bool {
        let (samples, rate) = if session.playing { session.samples() } else { (Vec::new(), 0) };
        self.analyzer.step(&samples, rate, seconds);
        if session.playing && session.settings.visual_rotate {
            // Once round in about 50 seconds, a little quicker when it is loud.
            self.turn = (self.turn + seconds * (0.08 + 0.25 * self.energy())) % TAU;
        }
        self.fade = settled(self.fade, 1., seconds, 4.);
        self.fade < 1. || self.analyzer.levels().iter().any(|level| *level > 0.002)
    }

    /// Let go of the backdrop before this one, once it is covered.
    pub fn tidy(&mut self, window: &mut Window, cx: &mut App) {
        if self.fade >= 1.
            && let Some(old) = self.before.take()
        {
            cx.drop_image(old, Some(window));
        }
    }
}

/// The theme's colours for what stands on the dark backdrop.
fn on_dark(p: Palette, primary: Hsla) -> Palette {
    Palette {
        primary,
        on_primary: hsla(0., 0., 0.07, 1.),
        on_surface: white(),
        on_surface_variant: white().opacity(0.72),
        surface_container_high: white().opacity(0.13),
        ..p
    }
}

impl NowPlaying {
    /// The colours of what is drawn over the backdrop.
    pub(super) fn colours_on_backdrop(&self, p: Palette, dark: bool, cx: &App) -> Palette {
        if dark {
            return p;
        }
        let accent = self.hub.session.read(cx).cover_accent;
        let primary = accent.or_else(|| theme_colours(p.primary).get(1).copied());
        on_dark(p, primary.map_or(p.primary, |colour| as_seen(colour, true)))
    }

    /// Have the backdrop of the playing cover made, if it is not there yet.
    /// That takes a moment, so it is done aside.
    pub(super) fn renew_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cover = self.hub.session.read(cx).current().and_then(|track| track.cover.clone());
        if self.visual.cover == cover {
            return;
        }
        self.visual.cover = cover.clone();
        let Some(cover) = cover else {
            self.visual.making = None;
            self.show_backdrop(None, window, cx);
            return;
        };
        let mood = Mood { dark: true, grey: false };
        let made = cx.background_spawn(async move { backdrop::make(&cover, mood) });
        self.visual.making = Some(cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, window, cx| this.show_backdrop(made, window, cx)).ok();
        }));
    }

    fn show_backdrop(&mut self, backdrop: Option<Arc<RenderImage>>, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing else lets go of a picture's place in the graphics memory.
        if let Some(old) = std::mem::replace(&mut self.visual.before, self.visual.backdrop.take()) {
            cx.drop_image(old, Some(window));
        }
        self.visual.backdrop = backdrop;
        self.visual.fade = 0.;
        cx.notify();
    }

    /// The ring over its backdrop, over the whole screen.
    pub(super) fn draw_visual(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let screen = window.viewport_size();
        let session = self.hub.session.read(cx);
        let track = session.current();
        let side = screen.width * RING;
        let levels = self.visual.analyzer.levels().to_vec();
        let across = side * cover_radius(&levels) * 2.;
        let middle = point(screen.width / 2., screen.height * MIDDLE);
        let ink = match session.settings.visual_gradient {
            true => self.tide.ink(),
            false => Ink { colours: Rc::from([p.primary]), drift: 0. },
        };
        let ring = Ring { levels, turn: self.visual.turn, ink, glow: p.primary, behind: rgb(0x0a0a12).into() };
        let layer = |picture: &Arc<RenderImage>, shows: f32| {
            // It is only light and colour, so it may be pulled to any shape.
            img(picture.clone()).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill).opacity(shows)
        };
        let words = track.filter(|_| !self.visual.bare).map(|track| {
            let under = match track.album.is_empty() {
                true => track.artist.clone(),
                false => format!("{} • {}", track.artist, track.album),
            };
            let quality = session.quality().unwrap_or_default().replace(" · ", "  /  ").to_uppercase();
            v_flex()
                .absolute()
                .top(parts::insets(window).top + px(12.))
                .left(px(20.))
                .right(px(20.))
                .child(parts::headline(track.title.clone(), 22.).truncate().text_color(white()))
                .child(div().mt(px(2.)).truncate().text_size(px(13.)).text_color(p.primary).child(under))
                .child(
                    div()
                        .mt(px(8.))
                        .truncate()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(white().opacity(0.9))
                        .child(quality),
                )
        });
        div()
            .id("visual")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x07070d))
            .on_click(cx.listener(|this, _, _, cx| {
                this.visual.bare = !this.visual.bare;
                cx.notify();
            }))
            .children(self.visual.before.as_ref().filter(|_| self.visual.fade < 1.).map(|before| layer(before, 1.)))
            .children(self.visual.backdrop.as_ref().map(|backdrop| layer(backdrop, self.visual.fade)))
            .child(
                canvas(|_, _, _| (), move |bounds, _, window, _| ring.paint(bounds, window))
                    .absolute()
                    .left(middle.x - side / 2.)
                    .top(middle.y - side / 2.)
                    .size(side),
            )
            .children(track.map(|track| {
                div()
                    .absolute()
                    .left(middle.x - across / 2.)
                    .top(middle.y - across / 2.)
                    .child(parts::cover(track.cover.as_ref(), &track.album, across, across / 2.))
            }))
            .children(words)
    }
}

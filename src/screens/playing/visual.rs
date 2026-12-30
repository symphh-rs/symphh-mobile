//! Now playing: Visualiser. The sound drawn over the whole screen, on the
//! cover blurred until only its colours are left. It is dark in either theme.
//! A tap brings the buttons, another takes them away, and after a while they
//! go by themselves.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{ColorStyle, LyricPlace, ThemeChoice, Visualizer};
use symphh_engine::library::current_lyric;
use symphh_engine::visualizer::LyricRoom;

use super::lyrics::{self, Line, ruby_line};
use super::{FOOT, NowPlaying};
use crate::look::backdrop::{self, Mood};
use crate::look::drawing::Ink;
use crate::look::material::{Palette, as_seen, theme_colours};
use crate::look::parts;
use crate::look::scene::{Cover, Feel, Scene, Style};
use crate::look::seek::settled;
use crate::screens::{Over, Sheet};
use crate::session::{Lyrics, Session};

/// Under the backdrop, or in its place.
const DARK: u32 = 0x07070d;
/// Half the side of the cover in the tunnel, as a share of the screen's width.
const TUNNEL: f32 = 0.2;
/// Between the drawing and the lyrics.
const APART: f32 = 14.;
/// How high a line of lyrics is that is not sung right now.
const OTHER: f32 = 27.;

pub struct VisualPane {
    scene: Scene,
    /// The cover the backdrop was made of, or is being made of, and whether
    /// without its colours.
    cover: Option<(PathBuf, bool)>,
    backdrop: Option<Arc<RenderImage>>,
    /// The one before it, still there while the new one fades in.
    before: Option<Arc<RenderImage>>,
    /// How much of the new one shows.
    fade: f32,
    making: Option<Task<()>>,
    /// The buttons are away, or on their way.
    bare: bool,
    /// When a finger was last here.
    touched: Instant,
    /// How much of the buttons shows, and of the song's name.
    buttons: f32,
    names: f32,
    /// The room the lyrics have, which the drawing makes for them.
    room: LyricRoom,
    /// The sung line, and for how many seconds.
    line: Option<usize>,
    since: f32,
    /// It has yet to be drawn, and comes as it is to be.
    at_once: bool,
}

impl VisualPane {
    pub fn new() -> Self {
        Self {
            scene: Scene::new(),
            cover: None,
            backdrop: None,
            before: None,
            fade: 1.,
            making: None,
            bare: false,
            touched: Instant::now(),
            buttons: 1.,
            names: 1.,
            room: LyricRoom::default(),
            line: None,
            since: 0.,
            at_once: true,
        }
    }

    pub fn opened(&mut self) {
        self.bare = false;
        self.touched = Instant::now();
        self.at_once = true;
    }

    /// How much of the buttons and the switcher shows, 0..=1.
    pub fn buttons(&self) -> f32 {
        self.buttons
    }

    /// How lively the music is, 0..=1.
    pub fn energy(&self) -> f32 {
        self.scene.energy()
    }

    /// Listen to what plays and move on by `seconds`. True while something
    /// moves though no music plays.
    pub fn step(&mut self, session: &Session, over: &Over, seconds: f32) -> bool {
        let (settings, own) = (&session.settings, &session.own);
        let style = Style::chosen(settings.visualizer, own);
        let (samples, rate) = if session.playing { session.samples() } else { (Vec::new(), 0) };
        let feel = Feel { strength: own.visual_strength as f32 / 100., smoothness: own.visual_smoothness as f32 / 100. };
        self.scene.step(style, &samples, rate, session.playing, seconds, feel);
        self.fade = settled(self.fade, 1., seconds, 4.);

        // The buttons go after a while, though not from under the sheet, nor
        // while nothing moves.
        let sheet = over.height.get() > px(0.);
        if sheet || !session.playing {
            self.touched = Instant::now();
        }
        let after = Duration::from_secs(own.visual_hides_after.into());
        if !after.is_zero() && self.touched.elapsed() > after {
            self.bare = true;
        }
        let at_once = std::mem::take(&mut self.at_once);
        let pace = if at_once { 1e6 } else { 9. };
        let buttons = if self.bare || sheet { 0. } else { 1. };
        let names = if settings.visual_info && (!sheet || over.words.get()) { 1. } else { 0. };
        self.buttons = settled(self.buttons, buttons, seconds.max(0.001), pace);
        self.names = settled(self.names, names, seconds.max(0.001), pace);

        let timed = match &session.lyrics {
            _ if !settings.visual_lyrics || (sheet && !over.words.get()) => Some(false),
            Lyrics::Ready(lines) => Some(lines.iter().any(|line| line.at.is_some())),
            Lyrics::Unloaded | Lyrics::Loading => None,
            Lyrics::Missing | Lyrics::Failed => Some(false),
        };
        let making_room = self.room.step(timed, seconds, at_once);
        let line = match &session.lyrics {
            Lyrics::Ready(lines) => current_lyric(lines, session.lyric_position()),
            _ => None,
        };
        self.since = if line == self.line { self.since + seconds } else { 0. };
        self.line = line;

        let moving = self.buttons != buttons || self.names != names || making_room || self.since < 0.5;
        moving || self.fade < 1. || self.scene.restless()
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
        surface: rgb(0x0a0a12).into(),
        surface_container_high: white().opacity(0.13),
        ..p
    }
}

impl NowPlaying {
    /// The colours of what is drawn over the backdrop.
    pub(super) fn colours_on_backdrop(&self, p: Palette, dark: bool, cx: &App) -> Palette {
        if dark {
            // Lines that let some of what is behind through are mixed with it.
            return Palette { surface: rgb(0x0a0a12).into(), ..p };
        }
        let accent = self.hub.session.read(cx).cover_accent;
        let primary = accent.or_else(|| theme_colours(p.primary).get(1).copied());
        on_dark(p, primary.map_or(p.primary, |colour| as_seen(colour, true)))
    }

    /// Have the backdrop of the playing cover made, if it is not there yet.
    /// That takes a moment, so it is done aside.
    pub(super) fn renew_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.hub.session.read(cx);
        let grey = session.settings.color_style == ColorStyle::Mono;
        let cover = session.current().and_then(|track| track.cover.clone()).map(|cover| (cover, grey));
        if self.visual.cover == cover {
            return;
        }
        self.visual.cover = cover.clone();
        let Some((cover, grey)) = cover else {
            self.visual.making = None;
            self.show_backdrop(None, window, cx);
            return;
        };
        let made = cx.background_spawn(async move { backdrop::make(&cover, Mood { dark: true, grey }) });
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

    /// What `style` is drawn with: colours that flow, or one.
    fn visual_ink(&self, style: Style, session: &Session, p: Palette) -> Ink {
        if session.settings.visual_gradient && style.has_flow() {
            return self.tide.ink();
        }
        let mono = session.settings.color_style == ColorStyle::Mono;
        let accent = session.cover_accent.filter(|_| !mono && style == Style::Shared(Visualizer::Wave));
        Ink::Single(accent.map_or(p.primary, |colour| as_seen(colour, true)))
    }

    /// The drawing over its backdrop, over the whole screen, and what is
    /// written there.
    pub(super) fn draw_visual(&mut self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let screen = window.viewport_size();
        let (wide, high) = (f32::from(screen.width), f32::from(screen.height));
        let insets = parts::insets(window);
        let session = self.hub.session.read(cx);
        if session.settings.visual_lyrics {
            self.lyrics.renew(session, screen.width);
        }
        let (settings, own) = (&session.settings, &session.own);
        let style = Style::chosen(settings.visualizer, own);
        let track = session.current();
        let pane = &self.visual;

        // From the top: the name, the lyrics or the drawing, and what the
        // buttons or the sheet leave. The drawing has all that is left.
        let quality = session.quality().filter(|_| own.visual_quality);
        let names_high = if quality.is_some() { 82. } else { 60. };
        let top = f32::from(insets.top) + 10. + names_high * pane.names;
        let (bare, full) = (f32::from(insets.bottom) + 10., f32::from(FOOT + parts::above_line(insets.bottom, false)));
        let sheet = f32::from(self.hub.over.height.get());
        let foot = (bare + (full - bare) * pane.buttons).max(sheet + 10.);
        let lines = self.lyrics.lines();
        let around = settings.visual_layout.lines().min(5) / 2;
        let words_high = (high_of(&lines, settings.visual_translation) + (around * 2) as f32 * OTHER + 20.)
            .min((high - top - foot) * 0.5);
        let taken = (words_high + APART) * pane.room.share();
        let above = settings.visual_layout.lyrics == LyricPlace::Above;
        let words_top = if above { top } else { high - foot - taken };
        let (from, to) = match (style.fills_screen(), above) {
            (true, _) => (0., high - sheet),
            (false, true) => (top + taken, high - foot),
            (false, false) => (top, high - foot - taken),
        };
        let left = (to - from).max(40.);
        let size = if style.fills_screen() { 1. } else { own.visual_size as f32 / 100. };
        let (across, down) = match style.cover() {
            Cover::Round => {
                let side = (wide - 8.).min(left) * size;
                (side, side)
            }
            _ => ((wide - style.beside() * 2.) * size, left * size),
        };
        let middle = (wide / 2., from + left / 2.);
        // The tunnel begins at the cover, which has to fit between the words.
        let half = (wide * TUNNEL).min(left * 0.2);
        let picture = pane.scene.picture(style, settings.visual_rotate, self.visual_ink(style, session, p), p, across, half);
        let cover = track.filter(|_| own.visual_cover).and_then(|track| {
            let (side, corner) = match style.cover() {
                Cover::None => return None,
                // The Halo's first layer touches it, the others keep off.
                Cover::Round => {
                    let off = if style == Style::Shared(Visualizer::Halo) { 0. } else { across * 0.03 };
                    let side = picture.cover_radius() * across * 2. - off;
                    (side, side / 2.)
                }
                Cover::Square => (half * 2., half * 0.28),
            };
            Some(
                div()
                    .absolute()
                    .left(px(middle.0 - side / 2.))
                    .top(px(middle.1 - side / 2.))
                    .child(parts::cover(track.cover.as_ref(), &track.album, px(side), px(corner))),
            )
        });

        let layer = |picture: &Arc<RenderImage>, shows: f32| {
            // It is only light and colour, so it may be pulled to any shape.
            img(picture.clone()).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill).opacity(shows)
        };
        let backdrop = settings.backdrop();
        let plain = if settings.theme == ThemeChoice::Black { black() } else { rgb(DARK).into() };
        let names = track.filter(|_| pane.names > 0.01).map(|track| {
            let under = match track.album.is_empty() {
                true => track.artist.clone(),
                false => format!("{} • {}", track.artist, track.album),
            };
            v_flex()
                .absolute()
                .top(insets.top + px(12.))
                .left(px(20.))
                .right(px(64.))
                .opacity(pane.names)
                .child(parts::headline(track.title.clone(), 22.).truncate().text_color(white()))
                .child(div().mt(px(2.)).truncate().text_size(px(13.)).text_color(p.primary).child(under))
                .children(quality.map(|quality| {
                    div().mt(px(6.)).truncate().text_size(px(12.)).text_color(white().opacity(0.72)).child(quality)
                }))
        });
        let words = (taken > 1.).then(|| {
            let come = (pane.since / 0.22).min(1.);
            let come = come * come * (3. - 2. * come);
            let shows = ((pane.room.share() - 0.4) / 0.6).clamp(0., 1.);
            let near = |away: usize, before: bool| {
                let n = match (pane.line, before) {
                    (Some(line), true) => line.checked_sub(away),
                    (Some(line), false) => Some(line + away),
                    (None, true) => None,
                    (None, false) => Some(away - 1),
                };
                let text = n.and_then(|n| lines.get(n)).map(|line| line.text.clone()).unwrap_or_default();
                div()
                    .w_full()
                    .h(px(OTHER))
                    .flex_none()
                    .text_center()
                    .truncate()
                    .text_size(px(15.5))
                    .line_height(px(OTHER))
                    .text_color(white().opacity(0.56 - 0.16 * (away - 1) as f32))
                    .child(text)
            };
            let sung = pane.line.and_then(|line| lines.get(line));
            v_flex()
                .absolute()
                .top(px(words_top))
                .left_0()
                .w_full()
                .h(px(taken))
                .map(|all| if above { all.pb(px(APART)) } else { all.pt(px(APART)) })
                .px(px(lyrics::SIDE))
                .justify_center()
                .overflow_hidden()
                .opacity(shows)
                // Over a drawing that goes on behind them they need some shade.
                .when(style.fills_screen(), |all| {
                    let shade = |angle: f32| {
                        div().absolute().left_0().w_full().h(relative(0.5)).bg(linear_gradient(
                            angle,
                            linear_color_stop(black().opacity(0.62), 0.),
                            linear_color_stop(black().opacity(0.), 1.),
                        ))
                    };
                    all.child(shade(0.).top_0()).child(shade(180.).bottom_0())
                })
                .child(
                    v_flex()
                        .relative()
                        .w_full()
                        .items_center()
                        .top(px(9. * (1. - come)))
                        .opacity(0.25 + 0.75 * come)
                        .children((1..=around).rev().map(|away| near(away, true)))
                        .child(draw_sung(sung, wide - lyrics::SIDE * 2., settings.visual_translation))
                        .children((1..=around).map(|away| near(away, false))),
                )
        });
        let options = (pane.buttons > 0.01).then(|| {
            let hub = self.hub.clone();
            div().absolute().top(insets.top + px(4.)).right(px(8.)).opacity(pane.buttons).child(
                parts::icon_button("visual-options", Lucide::SlidersHorizontal, white().opacity(0.9), p).on_click(
                    move |_, window, cx| {
                        cx.stop_propagation();
                        hub.sheet(Sheet::Visual, window, cx);
                    },
                ),
            )
        });
        div()
            .id("visual")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .bg(plain)
            .on_click(cx.listener(|this, _, _, cx| {
                this.visual.bare = !this.visual.bare;
                this.visual.touched = Instant::now();
                cx.notify();
            }))
            .children(pane.before.as_ref().filter(|_| backdrop && pane.fade < 1.).map(|before| layer(before, 1.)))
            .children(pane.backdrop.as_ref().filter(|_| backdrop).map(|made| layer(made, pane.fade)))
            .child(
                canvas(|_, _, _| (), move |bounds, _, window, _| picture.paint(bounds, window))
                    .absolute()
                    .left(px(middle.0 - across / 2.))
                    .top(px(middle.1 - down / 2.))
                    .w(px(across))
                    .h(px(down)),
            )
            .children(cover)
            .children(words)
            .children(names)
            .children(options)
    }
}

/// How high the sung line can get in this song: two rows of words with all
/// that goes over and under them.
fn high_of(lines: &[Line], english: bool) -> f32 {
    let any = |has: fn(&Line) -> bool| lines.iter().any(has);
    let row = if any(|line| line.ruby.is_some()) { lyrics::WORDS * 1.25 + 13.5 } else { lyrics::WORDS * 1.3 };
    let reading = if any(|line| line.reading.is_some()) { 40. } else { 0. };
    let under = if english && any(|line| line.english.is_some()) { 41. } else { 0. };
    row * 2. + reading + under
}

/// The line that is sung, with its readings.
fn draw_sung(line: Option<&Line>, room: f32, english: bool) -> Div {
    let size = line.map_or(lyrics::WORDS, |line| line.size_for_two(room));
    let under = |text: &SharedString, strength: f32| {
        div()
            .w_full()
            .pt(px(2.))
            .text_center()
            .text_size(px(14.))
            .line_height(px(19.))
            .line_clamp(2)
            .text_color(white().opacity(strength))
            .child(text.clone())
    };
    let words = line.map(|line| match &line.ruby {
        Some(parts) => ruby_line(parts, size).justify_center(),
        None => div()
            .w_full()
            .text_center()
            .text_size(px(size))
            .line_height(px(size * 1.3))
            .line_clamp(3)
            .child(line.text.clone()),
    });
    v_flex()
        .w_full()
        .min_h(px(lyrics::WORDS * 1.3))
        .text_color(white())
        .font_weight(FontWeight::MEDIUM)
        .children(words)
        .child(
            v_flex()
                .w_full()
                .font_weight(FontWeight::NORMAL)
                .children(line.and_then(|line| line.reading.as_ref()).map(|text| under(text, 0.78)))
                .children(line.filter(|_| english).and_then(|line| line.english.as_ref()).map(|text| under(text, 0.66))),
        )
}

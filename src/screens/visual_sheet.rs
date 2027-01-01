//! The visualiser's own settings, in a sheet that leaves the picture over it
//! free: what is picked shows there at once.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::LyricPlace;

use super::Hub;
use super::setting::Rows;
use crate::look::drawing::Ink;
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::scene::{Cover, Style, sample};
use crate::look::scrollbar::{self, Scrolls};
use crate::look::slider::Scale;
use crate::session::{Session, Translation};

pub const STRENGTH: Scale = Scale::new(50., 150., 5.);
pub const SMOOTHNESS: Scale = Scale::new(0., 100., 5.);
pub const SIZE: Scale = Scale::new(50., 100., 5.);

const COLOURS: [(&str, bool); 2] = [("From the cover", true), ("One colour", false)];
const BEHIND: [(&str, bool); 2] = [("Blurred cover", true), ("Plain", false)];
const PLACES: [(&str, bool); 2] = [("Above the drawing", true), ("Below it", false)];
const LINES: [(&str, u8); 3] = [("1", 1), ("3", 3), ("5", 5)];
const HIDES: [(&str, u32); 4] = [("Never", 0), ("3 s", 3), ("5 s", 5), ("10 s", 10)];

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Style,
    Look,
    Words,
}

const PARTS: [(&str, Part); 3] = [("Style", Part::Style), ("Look", Part::Look), ("Words", Part::Words)];

pub struct VisualSheet {
    rows: Rows,
    shows: Part,
    scroll: ScrollHandle,
}

impl VisualSheet {
    pub fn new(hub: Hub, cx: &mut Context<Self>) -> Self {
        hub.over.words.set(false);
        cx.observe(&hub.session, |_, _, cx| cx.notify()).detach();
        Self { rows: Rows::new(hub), shows: Part::Style, scroll: ScrollHandle::new() }
    }

    fn turn_to(&mut self, part: usize, cx: &mut Context<Self>) {
        self.shows = PARTS[part].1;
        // The words come back over the picture while they are what is set.
        self.rows.hub.over.words.set(self.shows == Part::Words);
        self.scroll = ScrollHandle::new();
        cx.notify();
    }
}

/// The styles, each as a small picture of itself.
pub fn draw_styles(rows: &Rows, session: &Session, p: Palette) -> Div {
    const ACROSS: usize = 4;
    const HIGH: f32 = 60.;
    let chosen = Style::chosen(session.settings.visualizer, &session.own);
    let rotate = session.settings.visual_rotate;
    let one = |(n, (style, name)): (usize, (Style, &'static str))| {
        let on = style == chosen;
        let half = if style.cover() == Cover::Square { 9. } else { 0. };
        let picture = sample(style, rotate, Ink::Single(p.primary), p, 60., half);
        let radius = picture.cover_radius() * HIGH * 0.9;
        v_flex()
            .id(("style", n))
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(5.))
            .active(|one| one.opacity(0.7))
            .on_click(rows.tapped(move |session, cx| session.show_style(style, cx)))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(HIGH))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .bg(p.surface_container_highest)
                    .child(
                        canvas(|_, _, _| (), move |bounds, _, window, _| picture.paint(bounds, window))
                            .absolute()
                            .top(px(HIGH * 0.05))
                            .bottom(px(HIGH * 0.05))
                            .left(px(8.))
                            .right(px(8.)),
                    )
                    // Where the cover would be.
                    .when(style.cover() != Cover::None, |all| {
                        let half = if half > 0. { half } else { radius - 1. };
                        all.child(
                            div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(
                                div()
                                    .size(px(half * 2.))
                                    .rounded(px(if style.cover() == Cover::Square { 4. } else { half }))
                                    .bg(p.primary.opacity(0.5)),
                            ),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .rounded(px(14.))
                            .border_2()
                            .border_color(if on { p.primary } else { transparent_black() }),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .whitespace_nowrap()
                    .text_color(if on { p.on_surface } else { p.on_surface_variant })
                    .child(name),
            )
            .into_any_element()
    };
    let mut all: Vec<AnyElement> = Style::all().into_iter().enumerate().map(one).collect();
    // The last row is as wide as the others.
    while !all.len().is_multiple_of(ACROSS) {
        all.push(div().flex_1().into_any_element());
    }
    let mut lines = v_flex().gap(px(12.));
    let mut all = all.into_iter().peekable();
    while all.peek().is_some() {
        lines = lines.child(div().flex().w_full().gap(px(8.)).children(all.by_ref().take(ACROSS).collect::<Vec<_>>()));
    }
    lines
}

fn percent(value: u32) -> String {
    format!("{value}%")
}

/// How it is drawn.
pub fn draw_look(rows: &Rows, session: &Session, p: Palette) -> Div {
    let (settings, own) = (&session.settings, &session.own);
    let style = Style::chosen(settings.visualizer, own);
    v_flex()
        // A style in one colour has nothing to choose.
        .when(style.has_flow(), |all| {
            all.child(rows.pill_row("visual-colours", "Colours", &COLOURS, settings.visual_gradient, p, |session, on, cx| {
                session.change_settings(|settings| settings.visual_gradient = on, cx)
            }))
        })
        .child(rows.pill_row("visual-behind", "Behind it", &BEHIND, settings.backdrop(), p, |session, on, cx| {
            session.change_settings(|settings| settings.visual_backdrop = Some(on), cx)
        }))
        .child(rows.amount(
            "visual-strength",
            "How strongly it reacts",
            percent(own.visual_strength),
            STRENGTH,
            own.visual_strength as f32,
            p,
            |session, value, cx| session.try_own(|own| own.visual_strength = value as u32, cx),
        ))
        .child(rows.amount(
            "visual-smoothness",
            "How smoothly it moves",
            percent(own.visual_smoothness),
            SMOOTHNESS,
            own.visual_smoothness as f32,
            p,
            |session, value, cx| session.try_own(|own| own.visual_smoothness = value as u32, cx),
        ))
        .when(!style.fills_screen(), |all| {
            all.child(rows.amount(
                "visual-size",
                "Size",
                percent(own.visual_size),
                SIZE,
                own.visual_size as f32,
                p,
                |session, value, cx| session.try_own(|own| own.visual_size = value as u32, cx),
            ))
        })
        .when(style.cover() == Cover::Round, |all| {
            all.child(rows.switch("visual-turns", "Turns with the music", None, settings.visual_rotate, p, |session, on, cx| {
                session.change_settings(|settings| settings.visual_rotate = on, cx)
            }))
        })
        .when(style.cover() != Cover::None, |all| {
            all.child(rows.switch("visual-cover", "Cover in the middle", None, own.visual_cover, p, |session, on, cx| {
                session.change_own(|own| own.visual_cover = on, cx)
            }))
        })
}

/// What is written over it, and when the buttons go.
pub fn draw_words(rows: &Rows, session: &Session, p: Palette) -> Div {
    let (settings, own) = (&session.settings, &session.own);
    let above = settings.visual_layout.lyrics == LyricPlace::Above;
    let lines = settings.visual_layout.lines().min(5) as u8;
    v_flex()
        .child(rows.switch("visual-names", "Song and artist", None, settings.visual_info, p, |session, on, cx| {
            session.change_settings(|settings| settings.visual_info = on, cx)
        }))
        .when(settings.visual_info, |all| {
            all.child(rows.switch("visual-quality", "Format and bitrate", None, own.visual_quality, p, |session, on, cx| {
                session.change_own(|own| own.visual_quality = on, cx)
            }))
        })
        .child(rows.switch("visual-lyrics", "Lyrics", None, settings.visual_lyrics, p, |session, on, cx| {
            session.change_settings(|settings| settings.visual_lyrics = on, cx)
        }))
        .when(settings.visual_lyrics, |all| {
            all.child(div().py(px(4.)).child(rows.pills("visual-place", &PLACES, above, true, p, |session, above, cx| {
                let place = if above { LyricPlace::Above } else { LyricPlace::Below };
                session.change_settings(|settings| settings.visual_layout.lyrics = place, cx)
            })))
            .child(rows.pill_row("visual-lines", "Lines at a time", &LINES, lines, p, |session, lines, cx| {
                session.change_settings(|settings| settings.visual_layout.lyric_lines = lines, cx)
            }))
            .child(rows.switch("visual-furigana", "Furigana", None, settings.furigana, p, |session, on, cx| {
                session.change_settings(|settings| settings.furigana = on, cx)
            }))
            .child(rows.switch("visual-latin", "Latin reading", None, settings.romanize_lyrics, p, |session, on, cx| {
                session.change_settings(|settings| settings.romanize_lyrics = on, cx)
            }))
            .child(rows.switch("visual-english", "English translation", None, settings.visual_translation, p, |session, on, cx| {
                session.change_settings(|settings| settings.visual_translation = on, cx);
                // Turned on, it is fetched for this song if it isn't here yet.
                let shows = !session.english.is_empty() && session.show_english;
                if on && !shows && session.translation != Translation::Working && session.can_translate() {
                    session.toggle_translation(false, cx);
                }
            }))
        })
        .child(rows.pill_row("visual-hides", "Hide the buttons", &HIDES, own.visual_hides_after, p, |session, after, cx| {
            session.change_own(|own| own.visual_hides_after = after, cx)
        }))
        .child(rows.switch("visual-awake", "Keep the screen on", None, own.visual_awake, p, |session, on, cx| {
            session.change_own(|own| own.visual_awake = on, cx)
        }))
}

impl Render for VisualSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut p = cx.m3();
        if p.surface_container == p.surface {
            // In the black theme the sheet has the colour that tracks have.
            p.surface_container_high = p.surface_container_highest;
        }
        let session = self.rows.hub.session.read(cx);
        let shown = match self.shows {
            Part::Style => draw_styles(&self.rows, session, p),
            Part::Look => draw_look(&self.rows, session, p),
            Part::Words => draw_words(&self.rows, session, p),
        };
        let names = PARTS.map(|(name, _)| name);
        let at = PARTS.iter().position(|(_, part)| *part == self.shows);
        let view = cx.entity().downgrade();
        let tabs = parts::switcher("visual-part", &names, at, p, move |n, _, cx| {
            view.update(cx, |this, cx| this.turn_to(n, cx)).ok();
        });
        // While there is more above, a finger going down scrolls and does not
        // pull the sheet.
        let scroll = self.scroll.clone();
        v_flex().size_full().child(div().flex_none().px(SIDE).pb(px(12.)).child(tabs)).child(
            div()
                .id("visual-room")
                .relative()
                .flex_1()
                .min_h_0()
                .on_scroll(move |event, _, cx| {
                    if event.touch_phase == TouchPhase::Started && scroll.offset().y < px(-1.) {
                        cx.stop_propagation();
                    }
                })
                .child(
                    div()
                        .id("visual-settings")
                        .size_full()
                        .overflow_y_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.scroll)
                        .px(SIDE)
                        .child(shown.pb(px(8.))),
                )
                .child(scrollbar::bar(Scrolls::Page(self.scroll.clone()), px(0.)).beside()),
        )
    }
}

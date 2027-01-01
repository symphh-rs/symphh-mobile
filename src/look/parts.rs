//! The parts that every screen is put together from, so that all of them look
//! and answer to a finger the same way.
//!
//! Sizes are the approved drawings'. Whatever can be tapped is at least 44
//! points high and wide, which is what a finger needs.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::library::{Track, format_time, hue_of};

use super::material::{DISPLAY_FONT, Material as _, Palette, art};

/// The room left at the sides of a page.
pub const SIDE: Pixels = px(18.);
/// How rows in lists are drawn, as the settings have it: lower, and without
/// covers. All of them ask, and none is drawn from another thread.
static COMPACT: AtomicBool = AtomicBool::new(false);
static COVERS: AtomicBool = AtomicBool::new(true);

pub fn set_rows(compact: bool, covers: bool) {
    COMPACT.store(compact, Ordering::Relaxed);
    COVERS.store(covers, Ordering::Relaxed);
}

/// The height of a row with a cover in it, and the size of that.
pub fn row_height() -> Pixels {
    if COMPACT.load(Ordering::Relaxed) { px(48.) } else { px(60.) }
}

pub fn row_picture() -> Pixels {
    if COMPACT.load(Ordering::Relaxed) { px(36.) } else { px(46.) }
}

/// The least a finger can hit for sure.
pub const TOUCH: Pixels = px(44.);

/// What the phone keeps of the screen: the clock and the notch at the top,
/// the line to swipe at the bottom.
pub fn insets(window: &Window) -> Edges<Pixels> {
    #[cfg(debug_assertions)]
    if let Some((top, bottom)) = pretend("SYMPHH_MOBILE_INSETS") {
        return Edges { top, bottom, ..Default::default() };
    }
    window.insets().safe_area
}

/// The room to leave under what stands at the screen's bottom, of which the
/// phone keeps `bottom` for the line to swipe. `snug`: it may reach a little
/// into that on an iPhone, which has room to spare around its line. Android's
/// line fills its place, and wants a gap besides.
pub fn above_line(bottom: Pixels, snug: bool) -> Pixels {
    match (cfg!(target_os = "ios"), snug) {
        (true, true) => (bottom - px(12.)).max(px(6.)),
        (true, false) => bottom.max(px(12.)),
        (false, true) => bottom + px(6.),
        (false, false) => bottom + px(12.),
    }
}

/// How much of the screen the keyboard covers, from the bottom up.
pub fn keyboard(window: &Window) -> Pixels {
    #[cfg(debug_assertions)]
    if let Some((height, _)) = pretend("SYMPHH_MOBILE_KEYBOARD") {
        return height;
    }
    window.insets().ime.bottom
}

/// For looking at the screens on a computer as a phone would show them:
/// `SYMPHH_MOBILE_INSETS=48,34` and `SYMPHH_MOBILE_KEYBOARD=336`.
#[cfg(debug_assertions)]
fn pretend(name: &str) -> Option<(Pixels, Pixels)> {
    let value = std::env::var(name).ok()?;
    let mut numbers = value.split(',').filter_map(|part| part.trim().parse::<f32>().ok());
    Some((px(numbers.next()?), px(numbers.next().unwrap_or(0.))))
}

/// A cover, or a picture in its place made from `seed`, which also shows
/// while the cover is being read.
pub fn cover(path: Option<&PathBuf>, seed: &str, size: Pixels, radius: Pixels) -> AnyElement {
    let hue = hue_of(seed);
    let Some(path) = path else { return art(hue, size, radius).into_any_element() };
    img(path.clone())
        .flex_none()
        .size(size)
        .rounded(radius)
        .object_fit(ObjectFit::Cover)
        .with_loading(move || art(hue, size, radius).into_any_element())
        .with_fallback(move || art(hue, size, radius).into_any_element())
        .into_any_element()
}

pub fn icon(name: Lucide, size: f32, colour: Hsla) -> Icon {
    Icon::new(name).with_size(px(size)).text_color(colour)
}

/// An icon to tap. Give it `on_click`.
pub fn icon_button(id: impl Into<ElementId>, name: Lucide, colour: Hsla, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .size(TOUCH)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .active(move |style| style.bg(p.pressed()))
        .child(icon(name, 22., colour))
}

/// A large button with words, as wide as it is let. `filled` is for the one
/// thing a page is there for.
pub fn pill(id: impl Into<ElementId>, picture: Option<Lucide>, label: impl Into<SharedString>, filled: bool, p: Palette) -> Stateful<Div> {
    let (back, front) =
        if filled { (p.primary, p.on_primary) } else { (p.surface_container_highest, p.on_surface) };
    h_flex()
        .id(id)
        .flex_1()
        .h(TOUCH)
        .px_4()
        .gap_2()
        .justify_center()
        .rounded_full()
        .bg(back)
        .text_color(front)
        .text_size(px(14.5))
        .font_weight(FontWeight::MEDIUM)
        .active(|style| style.opacity(0.8))
        .children(picture.map(|name| icon(name, 18., front)))
        .child(label.into())
}

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One of a few: a rounded track with a pill for each, the chosen one filled.
/// The same as the desktop's.
pub fn switcher(
    id: &'static str,
    labels: &[&'static str],
    chosen: Option<usize>,
    p: Palette,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let on_pick: OnPick = Rc::new(on_pick);
    let pills = labels.iter().enumerate().map(|(n, label)| {
        let (on, on_pick) = (chosen == Some(n), on_pick.clone());
        segment((id, n), on, p).flex_1().child(*label).on_click(move |_, window, cx| on_pick(n, window, cx))
    });
    track(p).children(pills)
}

/// The track of a switcher, for one that is not only words.
pub fn track(p: Palette) -> Div {
    h_flex().w_full().p_1().gap_0p5().rounded(px(22.)).bg(p.surface_container_high)
}

/// One pill of a switcher.
pub fn segment(id: impl Into<ElementId>, on: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(36.))
        .px_2()
        .gap(px(7.))
        .justify_center()
        .rounded(px(18.))
        .text_size(px(13.5))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(if on { p.on_primary } else { p.on_surface })
        .when(on, |pill| pill.bg(p.primary))
        .when(!on, |pill| pill.active(move |style| style.bg(p.pressed())))
}

/// The name of a page, or of a sheet.
pub fn headline(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .font_family(DISPLAY_FONT)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(size))
        .line_height(relative(1.2))
        .child(text.into())
}

/// The name of a part of a page.
pub fn section(text: impl Into<SharedString>) -> Div {
    headline(text, 18.).px(SIDE).pt(px(18.)).pb(px(10.))
}

/// A line of small, quiet text.
pub fn quiet(text: impl Into<SharedString>, p: Palette) -> Div {
    div().text_size(px(13.)).text_color(p.on_surface_variant).child(text.into())
}

/// Two lines beside a cover: what it is, and whose. Each is cut off where
/// there is no more room.
pub fn two_lines(title: impl Into<SharedString>, under: impl Into<SharedString>, title_colour: Hsla, p: Palette) -> Div {
    two_lines_of(title, title_colour)
        .child(div().truncate().text_size(px(12.5)).text_color(p.on_surface_variant).child(under.into()))
}

/// The first of them, for a second that is more than words.
pub fn two_lines_of(title: impl Into<SharedString>, title_colour: Hsla) -> Div {
    v_flex().flex_1().min_w_0().child(
        div().truncate().text_size(px(14.5)).font_weight(FontWeight::MEDIUM).text_color(title_colour).child(title.into()),
    )
}

/// The frame of a row: as wide as the page, with a rounded shape of its own
/// that shows under a finger, or all the time when it is `on`.
pub fn row(id: impl Into<ElementId>, on: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(row_height())
        .mx(px(8.))
        .px(px(10.))
        .gap_3()
        .rounded(px(14.))
        .when(on, |row| row.bg(p.secondary_container))
        .active(move |style| style.bg(if on { p.secondary_container } else { p.pressed() }))
}

/// What stands before a song in a row.
pub enum Lead {
    Cover(Option<PathBuf>),
    /// Its number on its album.
    Number(u32),
    /// Nothing: the row begins with the words.
    #[allow(dead_code)]
    Nothing,
}

/// A finger that rests on `row`, or the mouse's other button, does `on`.
///
/// `on_aux_click` alone is not enough: GPUI hands a long press on as itself,
/// and one that nobody takes counts as a tap when the finger is lifted.
pub fn long_press(row: Stateful<Div>, on: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let on = Rc::new(on);
    let pressed = on.clone();
    row.on_aux_click(move |_, window, cx| on(window, cx)).child(
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    let ours = phase.bubble() && event.phase == TouchPhase::Started && hitbox.is_hovered(window);
                    if ours && !window.default_prevented() {
                        window.prevent_default();
                        cx.stop_propagation();
                        pressed(window, cx);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// A song. `under` is the second line, mostly its artist. `on`: it is the one
/// that plays. Give it `on_click`, and `long_press` for its menu. `Hub::song`
/// does both.
pub fn song_row(id: impl Into<ElementId>, track: &Track, lead: Lead, under: impl Into<SharedString>, on: bool, p: Palette) -> Stateful<Div> {
    let lead = match lead {
        Lead::Cover(_) if !COVERS.load(Ordering::Relaxed) => None,
        Lead::Cover(path) => Some(cover(path.as_ref(), &track.album, row_picture(), px(9.))),
        Lead::Number(number) => Some(
            div()
                .w(px(26.))
                .flex_none()
                .text_center()
                .text_size(px(13.5))
                .text_color(p.on_surface_variant)
                .child(if number > 0 { number.to_string() } else { "–".into() })
                .into_any_element(),
        ),
        Lead::Nothing => None,
    };
    let title_colour = if on { p.primary } else { p.on_surface };
    row(id, on, p)
        .children(lead)
        .child(two_lines(track.title.clone(), under, title_colour, p))
        .when(track.secs > 0, |row| row.child(quiet(format_time(track.secs), p).flex_none().text_size(px(12.5))))
}

/// A switch, for a row that is tapped as a whole.
pub fn toggle(on: bool, p: Palette) -> Div {
    let knob = if on { px(20.) } else { px(16.) };
    div()
        .flex_none()
        .w(px(46.))
        .h(px(28.))
        .rounded_full()
        .flex()
        .items_center()
        .map(|track| match on {
            true => track.justify_end().px(px(4.)).bg(p.primary),
            false => track.justify_start().px(px(5.)).bg(p.surface_container_highest).border_1().border_color(p.outline),
        })
        .child(div().size(knob).rounded_full().bg(if on { p.on_primary } else { p.outline }))
}

/// A group of settings or facts, on a surface of its own.
pub fn card(p: Palette) -> Div {
    v_flex().mx(px(12.)).p(px(16.)).rounded(px(20.)).bg(p.surface_container_low)
}

/// What a page says when it has nothing to show.
pub fn empty(name: Lucide, title: impl Into<SharedString>, text: impl Into<SharedString>, p: Palette) -> Div {
    v_flex()
        .w_full()
        .items_center()
        .px(px(36.))
        .py(px(48.))
        .gap_2()
        .text_center()
        .child(icon(name, 40., p.outline))
        .child(headline(title, 20.))
        .child(quiet(text, p))
}

/// The top of a page that was opened from another: the arrow back, and what
/// is given for the right side.
pub fn page_bar(hub: &crate::screens::Hub, title: Option<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let p = cx.m3();
    let hub = hub.clone();
    h_flex()
        .w_full()
        .flex_none()
        .h(px(52.))
        .px(px(6.))
        .gap_1()
        .child(
            icon_button("back", Lucide::ArrowLeft, p.on_surface, p)
                .on_click(move |_, window, cx| hub.back(window, cx)),
        )
        .child(div().flex_1().min_w_0().children(title.map(|title| headline(title, 24.).truncate())))
        .children(right)
}

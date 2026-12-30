//! The settings.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{ColorStyle, Settings, ThemeChoice};

use super::sheets::{self, Held};
use super::{Hub, Sheet};
use crate::look::material::{Material as _, PALETTES, Palette};
use crate::look::parts::{self, TOUCH};
use crate::session::Session;

const THEMES: [(&str, ThemeChoice); 4] = [
    ("System", ThemeChoice::System),
    ("Light", ThemeChoice::Light),
    ("Dark", ThemeChoice::Dark),
    ("Black", ThemeChoice::Black),
];

const STYLES: [(&str, ColorStyle); 5] = [
    ("Tonal", ColorStyle::Tonal),
    ("Vibrant", ColorStyle::Vibrant),
    ("Expressive", ColorStyle::Expressive),
    ("Faithful", ColorStyle::Faithful),
    ("Mono", ColorStyle::Mono),
];

/// The sizes offered for the songs kept from servers, in megabytes.
const ROOM: [u32; 6] = [500, 1024, 2 * 1024, 5 * 1024, 10 * 1024, 20 * 1024];

const SOURCE_CODE: &str = "https://github.com/symphh-rs/symphh-mobile";

pub struct SettingsPage {
    hub: Hub,
}

impl SettingsPage {
    pub fn new(hub: Hub, _: &mut Window, cx: &mut Context<Self>) -> Self {
        hub.session.update(cx, |session, cx| session.count_cache(cx));
        Self { hub }
    }

    /// Something to do with the session when a row is tapped.
    fn tapped(&self, does: impl Fn(&mut Session, &mut Context<Session>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let session = self.hub.session.clone();
        move |_, _, cx| session.update(cx, |session, cx| does(session, cx))
    }

    /// A row with a switch, tapped as a whole.
    fn switch(
        &self,
        id: &'static str,
        label: &'static str,
        about: Option<&'static str>,
        on: bool,
        p: Palette,
        set: impl Fn(&mut Session, bool, &mut Context<Session>) + 'static,
    ) -> Stateful<Div> {
        row(label, about.map(Into::into), Some(parts::toggle(on, p).into_any_element()), p)
            .id(id)
            .active(|row| row.opacity(0.7))
            .on_click(self.tapped(move |session, cx| set(session, !on, cx)))
    }

    /// One of a few in pills. `wide`: they share the whole width.
    fn pills<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        all: &[(&'static str, T)],
        chosen: T,
        wide: bool,
        p: Palette,
        set: fn(&mut Settings, T),
    ) -> Div {
        let pills = all.iter().enumerate().map(|(n, &(label, value))| {
            let pill = parts::segment((id, n), value == chosen, p).text_size(px(13.));
            let pill = if wide { pill.flex_auto().px_0() } else { pill.flex_none().px(px(11.)) };
            pill.child(label)
                .on_click(self.tapped(move |session, cx| session.change_settings(|settings| set(settings, value), cx)))
        });
        let track = parts::track(p).children(pills);
        if wide { track } else { track.w_auto().flex_none() }
    }

    fn draw_look(&self, settings: &Settings, p: Palette) -> Div {
        let theme = self.pills("theme", &THEMES, settings.theme, false, p, |settings, theme| settings.theme = theme);
        let style = self.pills("colour-style", &STYLES, settings.color_style, true, p, |settings, style| settings.color_style = style);
        card("Look", p)
            .child(row("Theme", None, Some(theme.into_any_element()), p))
            .child(self.switch("cover-colour", "Colour", Some("From the playing cover"), settings.cover_color, p, |session, on, cx| {
                session.change_settings(|settings| settings.cover_color = on, cx);
            }))
            // Without a cover to take them from, the colours come from one of these.
            .when(!settings.cover_color, |card| card.child(self.draw_palettes(settings.palette, p)))
            .child(div().pt(px(8.)).pb(px(6.)).child("Colour style"))
            .child(style)
    }

    fn draw_palettes(&self, chosen: u32, p: Palette) -> Div {
        let dots = PALETTES.iter().enumerate().map(|(n, &(_, seed))| {
            h_flex()
                .id(("palette", n))
                .flex_1()
                .h(TOUCH)
                .justify_center()
                .active(|dot| dot.opacity(0.7))
                .on_click(self.tapped(move |session, cx| session.change_settings(|settings| settings.palette = seed, cx)))
                .child(
                    div()
                        .size(px(32.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(seed))
                        .when(seed == chosen, |dot| {
                            dot.border_2().border_color(p.on_surface).child(parts::icon(Lucide::Check, 16., white()))
                        }),
                )
        });
        // The first and last stand at the card's edges, as the rows' words do.
        h_flex().mx(px(-6.)).children(dots)
    }

    fn draw_lyrics(&self, session: &Session, p: Palette) -> Div {
        let settings = &session.settings;
        let hub = self.hub.clone();
        let (said, coming, wrong) = dictionary_line(session);
        let chevron = parts::icon(Lucide::ChevronRight, 22., p.on_surface_variant);
        card("Lyrics", p)
            .child(self.switch("furigana", "Furigana", None, settings.furigana, p, |session, on, cx| {
                session.change_settings(|settings| settings.furigana = on, cx);
            }))
            .child(self.switch("latin", "Latin reading", None, settings.romanize_lyrics, p, |session, on, cx| {
                session.change_settings(|settings| settings.romanize_lyrics = on, cx);
            }))
            .child(
                row("Japanese dictionary", Some(said.into()), Some(chevron.into_any_element()), if wrong { alarmed(p) } else { p })
                    .id("dictionary")
                    .active(|row| row.opacity(0.7))
                    .on_click(move |_, window, cx| hub.sheet(Sheet::Dictionary, window, cx)),
            )
            .children(coming.map(|part| sheets::progress(part, p).mt(px(4.))))
    }

    fn draw_library(&self, session: &Session, p: Palette) -> Div {
        let settings = &session.settings;
        let (sizes, chosen) = rooms(settings.song_cache.then_some(settings.song_cache_mb));
        let hub = self.hub.clone();
        let chevron = parts::icon(Lucide::ChevronRight, 22., p.on_surface_variant);
        card("Library", p)
            .child(self.switch(
                "scrobble",
                "Scrobble to your server",
                Some("Tells it what you play"),
                settings.scrobble,
                p,
                |session, on, cx| session.set_scrobbling(on, cx),
            ))
            .child(self.switch(
                "auto-fetch",
                "Fetch missing lyrics and covers",
                Some("Looks online by title, artist and album"),
                settings.auto_fetch,
                p,
                |session, on, cx| session.change_settings(|settings| settings.auto_fetch = on, cx),
            ))
            .child(
                row(
                    "Keep played songs",
                    Some(kept(settings.song_cache.then_some(settings.song_cache_mb), session.cache_used).into()),
                    Some(chevron.into_any_element()),
                    p,
                )
                .id("song-cache")
                .active(|row| row.opacity(0.7))
                .on_click(move |_, window, cx| {
                    let (session, picked) = (hub.session.clone(), sizes.clone());
                    let pick = Sheet::Pick {
                        title: "Keep songs from servers".into(),
                        options: Rc::new(sizes.iter().map(|size| said_room(*size).into()).collect()),
                        chosen,
                        on_pick: Rc::new(move |n, _, cx| {
                            if let Some(&size) = picked.get(n) {
                                session.update(cx, |session, cx| session.keep_songs(size, cx));
                            }
                        }),
                    };
                    hub.sheet(pick, window, cx);
                }),
            )
    }

    fn draw_about(&self, p: Palette) -> Div {
        let fact = |said: &'static str| parts::quiet(said, p).flex_none().into_any_element();
        let chevron = parts::icon(Lucide::ChevronRight, 22., p.on_surface_variant);
        card("About", p)
            .child(row("sympHH", None, Some(fact(env!("CARGO_PKG_VERSION"))), p))
            .child(row("Licence", None, Some(fact("GPL-3.0")), p))
            .child(
                row("Source code", Some(SOURCE_CODE.trim_start_matches("https://").into()), Some(chevron.into_any_element()), p)
                    .id("source-code")
                    .active(|row| row.opacity(0.7))
                    .on_click(|_, _, cx| cx.open_url(SOURCE_CODE)),
            )
            .child(parts::quiet("Lyrics come from LRCLIB, translations from MyMemory.", p).pt(px(6.)).line_height(relative(1.4)))
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        v_flex().size_full().child(parts::page_bar(&self.hub, Some("Settings".into()), None, cx)).child(
            div().id("settings").flex_1().min_h_0().overflow_y_scroll().restrict_scroll_to_axis().child(
                v_flex()
                    .pt(px(6.))
                    .pb(px(16.) + self.hub.room_for_player(window, cx))
                    .gap(px(10.))
                    .child(self.draw_look(&session.settings, p))
                    .child(self.draw_lyrics(session, p))
                    .child(self.draw_library(session, p))
                    .child(self.draw_about(p)),
            ),
        )
    }
}

fn card(name: &'static str, p: Palette) -> Div {
    parts::card(p).py(px(14.)).child(parts::headline(name, 16.).mb(px(6.)))
}

/// What is set on the left, with a word about it, and what it is set to on
/// the right.
fn row(label: &'static str, about: Option<SharedString>, right: Option<AnyElement>, p: Palette) -> Div {
    h_flex()
        .min_h(TOUCH)
        .py(px(4.))
        .gap_3()
        .justify_between()
        .child(v_flex().flex_1().min_w_0().child(label).children(about.map(|about| {
            div().text_size(px(12.)).line_height(relative(1.35)).text_color(p.on_surface_variant).child(about)
        })))
        .children(right)
}

/// The colours with the quiet one turned into that of an error.
fn alarmed(p: Palette) -> Palette {
    Palette { on_surface_variant: p.error, ..p }
}

/// The dictionary in use in a line, how much of it is here while it is on its
/// way, and whether that went wrong.
fn dictionary_line(session: &Session) -> (String, Option<f32>, bool) {
    let Some(dictionary) = session.settings.japanese_dictionary else { return ("None".into(), None, false) };
    let name = sheets::called(dictionary);
    match sheets::held(session, dictionary) {
        Held::Here => (format!("{name} • {} MB", dictionary.pin().on_disk_mb), None, false),
        Held::Coming(part) => (format!("Getting {name}, {:.0}%", part * 100.), Some(part), false),
        Held::Failed(_) | Held::No => (format!("{name} could not be fetched"), None, true),
    }
}

/// The sizes to choose from, with what is set now among them, and its place.
/// `None` is to keep no songs.
fn rooms(set: Option<u32>) -> (Rc<Vec<Option<u32>>>, usize) {
    let mut sizes: Vec<Option<u32>> = std::iter::once(None).chain(ROOM.into_iter().map(Some)).collect();
    if !sizes.contains(&set) {
        sizes.push(set);
        sizes.sort();
    }
    let chosen = sizes.iter().position(|size| *size == set).unwrap_or(0);
    (Rc::new(sizes), chosen)
}

fn said_room(size: Option<u32>) -> String {
    match size {
        Some(size) => format!("Up to {}", megabytes(size as u64)),
        None => "None".into(),
    }
}

/// "Up to 2 GB, 340 MB now".
fn kept(most: Option<u32>, used: Option<u64>) -> String {
    let used = used.map(|bytes| match bytes.div_ceil(1024 * 1024) {
        0 => "none".to_string(),
        size => megabytes(size),
    });
    match (most, used) {
        // The song that plays stays until the next change.
        (None, Some(used)) if used != "none" => format!("None, {used} still here"),
        (None, _) => "None".into(),
        (most, Some(used)) => format!("{}, {used} now", said_room(most)),
        (most, None) => said_room(most),
    }
}

/// "340 MB", "1.5 GB", "20 GB".
fn megabytes(size: u64) -> String {
    match size as f64 / 1024. {
        few if few < 1. => format!("{size} MB"),
        some if some < 10. && some.fract() >= 0.05 => format!("{some:.1} GB"),
        many => format!("{many:.0} GB"),
    }
}

#[cfg(test)]
mod tests {
    // By name: all of GPUI would bring its own `test` along.
    use super::{ROOM, kept, rooms};

    #[test]
    fn a_size_from_elsewhere_is_among_those_to_choose_from() {
        let (sizes, chosen) = rooms(Some(2048));
        assert_eq!((sizes.len(), sizes[chosen]), (ROOM.len() + 1, Some(2048)));
        let (sizes, chosen) = rooms(Some(750));
        assert_eq!((sizes.len(), chosen, sizes[2]), (ROOM.len() + 2, 2, Some(750)));
        assert_eq!(rooms(None).1, 0);
    }

    #[test]
    fn what_is_kept_is_said_in_a_line() {
        assert_eq!(kept(Some(2048), Some(340 * 1024 * 1024)), "Up to 2 GB, 340 MB now");
        assert_eq!(kept(Some(500), Some(0)), "Up to 500 MB, none now");
        assert_eq!(kept(Some(1536), None), "Up to 1.5 GB");
        assert_eq!(kept(None, Some(0)), "None");
        assert_eq!(kept(None, Some(9_000_000)), "None, 9 MB still here");
    }
}

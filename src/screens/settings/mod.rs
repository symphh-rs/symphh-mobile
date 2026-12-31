//! The settings: groups with a page each, and a search over all of them.
//!
//! A page is a list of cards, and a card a list of rows, each with the words
//! it is found by. So the search shows the rows themselves, and what is found
//! can be set right there.

mod about;
pub mod away;
mod backup;
pub mod equaliser;
pub mod fades;
mod library;
mod look;
mod lyrics;
mod playback;
mod player;
mod resampling;
pub mod sound;
mod storage;

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::setting::Rows;
use super::{Hub, Page, visual_sheet};
use crate::look::material::{Material as _, Palette};
use crate::look::parts;
use crate::look::typing;
use crate::phone;
use crate::session::Session;

/// What the settings are sorted into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Sound,
    /// Led to from Sound, with the two after it.
    Equaliser,
    Fades,
    Resampling,
    Playback,
    Player,
    Look,
    /// Led to from Look.
    Home,
    Visualiser,
    Lyrics,
    Library,
    Storage,
    /// Headphones, the lock screen, the sleep timer.
    Away,
    Backup,
    About,
}

impl Group {
    /// The first page's, in its two cards.
    const FIRST: [&'static [Group]; 2] = [
        &[
            Group::Sound,
            Group::Playback,
            Group::Player,
            Group::Look,
            Group::Visualiser,
            Group::Lyrics,
            Group::Library,
            Group::Storage,
            Group::Away,
        ],
        &[Group::Backup, Group::About],
    ];
    /// All, in the order the search goes through them.
    const ALL: [Group; 15] = [
        Group::Sound,
        Group::Equaliser,
        Group::Fades,
        Group::Resampling,
        Group::Playback,
        Group::Player,
        Group::Look,
        Group::Home,
        Group::Visualiser,
        Group::Lyrics,
        Group::Library,
        Group::Storage,
        Group::Away,
        Group::Backup,
        Group::About,
    ];

    /// Whether this phone can do anything of what is in it.
    fn is_shown(self) -> bool {
        self != Group::Backup || phone::HAS_MORE
    }

    pub fn name(self) -> &'static str {
        match self {
            Group::Sound => "Sound",
            Group::Equaliser => "Equaliser",
            Group::Fades => "Crossfade and fades",
            Group::Resampling => "Resampling and surround",
            Group::Playback => "Playback",
            Group::Player => "Player",
            Group::Look => "Look",
            Group::Home => "What Home shows",
            Group::Visualiser => "Visualiser",
            Group::Lyrics => "Lyrics",
            Group::Library => "Library",
            Group::Storage => "Streaming and storage",
            Group::Away => "Headphones and lock screen",
            Group::Backup => "Backup",
            Group::About => "About",
        }
    }

    /// What is in it, for the first page.
    fn about(self) -> &'static str {
        match self {
            Group::Sound => "Equaliser, crossfade, volume, speed, sound path",
            Group::Playback => "Buttons, end of the queue, calls and other apps",
            Group::Player => "Small player, gestures, buttons, seek bar",
            Group::Look => "Theme, colours, lists, tabs, Home",
            Group::Equaliser | Group::Fades | Group::Resampling | Group::Home => "",
            Group::Visualiser => "14 styles, colours, words",
            Group::Lyrics => "Size, timing, furigana, dictionary",
            Group::Library => "Sources, scrobbling, missing covers",
            Group::Storage => "Quality from servers, kept songs",
            Group::Away => "Plugging in, notification, sleep timer",
            Group::Backup => "Save your settings, and bring them back",
            Group::About => concat!("Version ", env!("CARGO_PKG_VERSION"), ", licence, source code"),
        }
    }

    fn icon(self) -> Lucide {
        match self {
            Group::Sound | Group::Equaliser | Group::Fades | Group::Resampling => Lucide::SlidersHorizontal,
            Group::Playback => Lucide::ListMusic,
            Group::Player => Lucide::CirclePlay,
            Group::Look | Group::Home => Lucide::Palette,
            Group::Visualiser => Lucide::AudioLines,
            Group::Lyrics => Lucide::TextQuote,
            Group::Library => Lucide::Library,
            Group::Storage => Lucide::CloudDownload,
            Group::Away => Lucide::Headphones,
            Group::Backup => Lucide::ArchiveRestore,
            Group::About => Lucide::Info,
        }
    }

    fn cards(self, rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
        match self {
            Group::Sound => sound::cards(rows, session, p),
            Group::Equaliser => equaliser::cards(rows, session, p),
            Group::Fades => fades::cards(rows, session, p),
            Group::Resampling => resampling::cards(rows, session, p),
            Group::Playback => playback::cards(rows, session, p),
            Group::Player => player::cards(rows, session, p),
            Group::Look => look::cards(rows, session, p),
            Group::Home => look::home_cards(rows, session, p),
            Group::Visualiser => visual_cards(rows, session, p),
            Group::Lyrics => lyrics::cards(rows, session, p),
            Group::Library => library::cards(rows, session, p),
            Group::Storage => storage::cards(rows, session, p),
            Group::Away => away::cards(rows, session, p),
            Group::Backup => backup::cards(rows, p),
            Group::About => about::cards(rows, p),
        }
    }
}

/// Rows that belong together, on a surface of their own.
pub struct Card {
    name: Option<&'static str>,
    lines: Vec<Line>,
}

struct Line {
    /// What it is found by, besides the card's name.
    words: &'static str,
    body: AnyElement,
}

impl Card {
    pub fn new() -> Self {
        Self { name: None, lines: Vec::new() }
    }

    pub fn named(name: &'static str) -> Self {
        Self { name: Some(name), lines: Vec::new() }
    }

    /// One row. `words` is what it says, and what else it may be called.
    pub fn line(mut self, words: &'static str, body: impl IntoElement) -> Self {
        self.lines.push(Line { words, body: body.into_any_element() });
        self
    }

    /// One row, if there is reason for it now.
    pub fn line_if(self, on: bool, words: &'static str, body: impl FnOnce() -> AnyElement) -> Self {
        if on { self.line(words, body()) } else { self }
    }

    fn draw(self, p: Palette) -> Div {
        parts::card(p)
            .py(px(10.))
            .children(self.name.map(|name| {
                div()
                    .pt(px(4.))
                    .pb(px(4.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.primary)
                    .child(name)
            }))
            .children(self.lines.into_iter().map(|line| line.body))
    }
}

fn visual_cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    vec![
        Card::named("Style").line(
            "Style ring spokes halo bars line fill wave ridges dots led ascii tunnel",
            visual_sheet::draw_styles(rows, session, p).py(px(6.)),
        ),
        Card::named("Look").line(
            "Colours behind blurred cover strength reacts smoothly size turns rotate hide buttons keep screen on",
            visual_sheet::draw_look(rows, session, p),
        ),
        Card::named("Words").line(
            "Words song artist format bitrate lyrics above below lines furigana reading",
            visual_sheet::draw_words(rows, session, p),
        ),
    ]
}

/// Whether what is typed is found in this row: each of its words begins one
/// of the row's.
fn is_found(typed: &str, group: &str, card: Option<&str>, words: &str) -> bool {
    let all = format!("{group} {} {words}", card.unwrap_or_default()).to_lowercase();
    let all: Vec<&str> = all.split([' ', ',', '-']).collect();
    let typed = typed.to_lowercase();
    let mut typed = typed.split_whitespace().peekable();
    typed.peek().is_some() && typed.all(|word| all.iter().any(|known| known.starts_with(word)))
}

/// The page of one group.
pub struct GroupPage {
    rows: Rows,
    group: Group,
}

impl GroupPage {
    pub fn new(hub: Hub, group: Group, cx: &mut Context<Self>) -> Self {
        if group == Group::Storage {
            hub.session.update(cx, |session, cx| session.count_cache(cx));
        }
        Self { rows: Rows::new(hub), group }
    }
}

impl Render for GroupPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let cards = match self.group {
            // Drawn as a whole. The search has rows of it.
            Group::About => vec![about::page(p).into_any_element()],
            group => {
                let cards = group.cards(&self.rows, self.rows.hub.session.read(cx), p).into_iter();
                cards.map(|card| card.draw(p).into_any_element()).collect()
            }
        };
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.rows.hub, Some(self.group.name().into()), None, cx))
            .child(scrolled("group", &self.rows.hub, cards, window, cx))
    }
}

fn scrolled(id: &'static str, hub: &Hub, cards: Vec<AnyElement>, window: &Window, cx: &App) -> Stateful<Div> {
    let end = px(16.) + hub.room_for_player(window, cx) + parts::keyboard(window);
    div().id(id).flex_1().min_h_0().overflow_y_scroll().restrict_scroll_to_axis().child(
        v_flex().pt(px(6.)).pb(end).gap(px(10.)).children(cards),
    )
}

/// The first page.
pub struct SettingsPage {
    rows: Rows,
    input: Entity<InputState>,
    _typed: Subscription,
}

impl SettingsPage {
    pub fn new(hub: Hub, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let typed = cx.subscribe_in(&input, window, |_, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => window.blur(cx),
            _ => {}
        });
        Self { rows: Rows::new(hub), input, _typed: typed }
    }

    fn draw_field(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let typed = !self.input.read(cx).value().is_empty();
        h_flex()
            .id("settings-search")
            .flex_none()
            .mx(px(12.))
            .h(px(48.))
            .pl(px(16.))
            .rounded_full()
            .bg(p.surface_container_high)
            // The icon and the ends are part of the field too.
            .on_click(cx.listener(|this, _, window, cx| {
                this.input.update(cx, |input, cx| input.focus(window, cx));
            }))
            .child(parts::icon(Lucide::Search, 18., p.on_surface_variant))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .pl(px(10.))
                    .child(Input::new(&self.input).appearance(false).px_0().text_size(px(14.5)).text_color(p.on_surface))
                    .child(typing::listen_for_return(
                        &self.input,
                        self.input.focus_handle(cx),
                        Rc::new(|window: &mut Window, cx: &mut App| window.blur(cx)),
                    )),
            )
            .when(typed, |field| {
                field.child(parts::icon_button("clear", Lucide::X, p.on_surface_variant, p).on_click(cx.listener(
                    |this, _, window, cx| {
                        cx.stop_propagation();
                        this.input.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                            input.focus(window, cx);
                        });
                        cx.notify();
                    },
                )))
            })
            .when(!typed, |field| field.pr(px(16.)))
    }

    fn draw_groups(&self, p: Palette) -> Vec<AnyElement> {
        let group = |&group: &Group| {
            let hub = self.rows.hub.clone();
            h_flex()
                .id(group.name())
                .min_h(px(58.))
                .py(px(7.))
                .gap(px(16.))
                .active(|row| row.opacity(0.7))
                .on_click(move |_, window, cx| hub.open(Page::Setting(group), window, cx))
                .child(parts::icon(group.icon(), 21., p.on_surface_variant))
                .child(
                    v_flex().flex_1().min_w_0().child(group.name()).child(
                        div().text_size(px(12.)).line_height(relative(1.35)).text_color(p.on_surface_variant).child(group.about()),
                    ),
                )
                .child(parts::icon(Lucide::ChevronRight, 20., p.on_surface_variant))
        };
        Group::FIRST.iter().map(|groups| parts::card(p).py(px(6.)).children(groups.iter().filter(|group| group.is_shown()).map(group)).into_any_element()).collect()
    }

    /// The rows that what is typed finds, under the names of their groups.
    fn draw_found(&self, typed: &str, p: Palette, cx: &App) -> Vec<AnyElement> {
        let session = self.rows.hub.session.read(cx);
        let mut found = Vec::new();
        for group in Group::ALL {
            let cards = group.cards(&self.rows, session, p).into_iter();
            let lines: Vec<_> = cards
                .flat_map(|card| {
                    let name = card.name;
                    card.lines.into_iter().filter(move |line| is_found(typed, group.name(), name, line.words))
                })
                .map(|line| line.body)
                .collect();
            if lines.is_empty() {
                continue;
            }
            let hub = self.rows.hub.clone();
            let head = h_flex()
                .id(("found", group as usize))
                .min_h(px(34.))
                .gap(px(4.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.primary)
                .active(|head| head.opacity(0.7))
                .on_click(move |_, window, cx| hub.open(Page::Setting(group), window, cx))
                .child(group.name())
                .child(parts::icon(Lucide::ChevronRight, 16., p.primary));
            found.push(parts::card(p).py(px(8.)).child(head).children(lines).into_any_element());
        }
        if found.is_empty() {
            found.push(parts::empty(Lucide::Search, "Nothing found", "No setting goes by that name.", p).into_any_element());
        }
        found
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let typed = self.input.read(cx).value().trim().to_string();
        let cards = if typed.is_empty() { self.draw_groups(p) } else { self.draw_found(&typed, p, cx) };
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.rows.hub, Some("Settings".into()), None, cx))
            .child(self.draw_field(p, cx).mb(px(4.)))
            .child(scrolled("settings", &self.rows.hub, cards, window, cx))
    }
}

#[cfg(test)]
mod tests {
    // By name: all of GPUI would bring its own `test` along.
    use super::{Group, is_found};

    #[test]
    fn a_setting_is_found_by_the_start_of_any_of_its_words() {
        assert!(is_found("cross", "Sound", Some("Between songs"), "Crossfade blend"));
        assert!(is_found("Sound cross", "Sound", None, "Crossfade"));
        assert!(is_found("blend songs", "Sound", Some("Between songs"), "Crossfade blend"));
        assert!(!is_found("fade", "Sound", None, "Crossfade"), "not in the middle of one");
        assert!(!is_found("cross zebra", "Sound", None, "Crossfade"), "every word counts");
        assert!(!is_found("  ", "Sound", None, "Crossfade"));
    }

    #[test]
    fn the_search_goes_through_every_group_on_the_first_page() {
        for group in Group::FIRST.into_iter().flatten() {
            assert!(Group::ALL.contains(group), "{group:?}");
            assert!(!group.about().is_empty(), "{group:?} says what is in it");
        }
    }
}

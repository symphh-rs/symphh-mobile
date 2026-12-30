//! The test screen: what is to be found out on a phone, on one page.
//!
//! - GPUI draws, in the app's fonts, Japanese included, and keeps clear of
//!   the notch and the home bar.
//! - A tap is felt (the counter), and a list scrolls under a finger.
//! - The engine opens the phone's sound output and plays a tone through its
//!   whole chain, and goes on with the screen locked.
//! - The output can be opened again after it was lost.
//! - GPUI Kit's parts, which the desktop app's screens are made of, work on
//!   a phone: a text field that brings up the keyboard, a switch, a slider
//!   (it sets the tone's volume) and a button.

use std::time::Duration;

use gpui::{Context, Entity, FontWeight, Pixels, ScrollHandle, Stateful, Window, div, prelude::*, px, rgb};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::switch::Switch;
use symphh_engine::player::{Audio, Player};

use crate::place::Place;
use crate::{sound, tone};

// The desktop app's dark theme, as it comes out for a blue cover.
const SURFACE: u32 = 0x13131A;
const CARD: u32 = 0x1C1C24;
const RAISED: u32 = 0x32323D;
const ON_SURFACE: u32 = 0xE5E1EC;
const DIM: u32 = 0xC6C4D4;
const PRIMARY: u32 = 0x98D598;
const ON_PRIMARY: u32 = 0x00390F;
const WARNING: u32 = 0xFFB4AB;

/// How long the tone is, in seconds.
const TONE: u32 = 60;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Idle,
    Playing,
    Paused,
}

pub struct Trial {
    place: Place,
    /// Opened at the first play, once the phone has been told this is music.
    player: Option<Player>,
    state: State,
    taps: usize,
    /// The last thing that happened, in words, as it is also logged.
    said: String,
    /// GPUI Kit's parts on trial: what was typed, how loud, a switch, a count.
    typed: Entity<InputState>,
    volume: Entity<SliderState>,
    /// What the slider says, kept for an output that is opened later.
    level: f32,
    switched: bool,
    pressed: usize,
    /// The page as a whole scrolls, so that what is being typed in can be
    /// brought up above the phone's keyboard.
    page: ScrollHandle,
    /// How much of the screen the keyboard covered at the last drawing.
    keyboard: Pixels,
    /// A keyboard to pretend to, on a computer that has none on screen:
    /// `SYMPHH_TRIAL_KEYBOARD=336` covers that much a few seconds in.
    pretend_keyboard: Option<Pixels>,
}

/// Where GPUI Kit's parts are among the page's children, counted from 0.
const KIT_PARTS: usize = 6;

impl Trial {
    pub fn new(place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Four times a second: let the engine move on, and draw the position.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update_in(cx, |this, _, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // Where nobody can press Play (the simulator a build machine starts),
        // `SYMPHH_TRIAL_AUTOPLAY` has the app press it by itself, so that the
        // log and a picture show whether the sound output opened.
        if std::env::var_os("SYMPHH_TRIAL_AUTOPLAY").is_some() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update_in(cx, |this, _, cx| {
                    log::info!("playing by itself, as SYMPHH_TRIAL_AUTOPLAY asks");
                    this.play();
                    cx.notify();
                });
            })
            .detach();
        }

        if let Some(height) = std::env::var("SYMPHH_TRIAL_KEYBOARD").ok().and_then(|text| text.parse::<f32>().ok()) {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(6)).await;
                let _ = this.update_in(cx, |this, _, cx| {
                    this.pretend_keyboard = Some(px(height));
                    cx.notify();
                });
            })
            .detach();
        }

        let typed = cx.new(|cx| InputState::new(window, cx).placeholder("Type here"));
        cx.subscribe(&typed, |_, typed, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                log::info!("typed: {:?}", typed.read(cx).value());
                cx.notify();
            }
        })
        .detach();
        let volume = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.01).default_value(0.8));
        cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            let level = single(*value);
            this.level = level;
            if let Some(player) = &this.player {
                player.set_volume(level);
            }
            if matches!(event, SliderEvent::Release(_)) {
                log::info!("volume set to {level:.2}");
            }
            cx.notify();
        })
        .detach();

        Self {
            place,
            player: None,
            state: State::Idle,
            taps: 0,
            said: "Nothing played yet.".into(),
            typed,
            volume,
            level: 0.8,
            switched: false,
            pressed: 0,
            page: ScrollHandle::new(),
            keyboard: px(0.),
            pretend_keyboard: None,
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.poll();
            if self.state == State::Playing && player.finished() {
                self.state = State::Idle;
                self.say("The tone played to its end.");
            }
        }
        cx.notify();
    }

    fn say(&mut self, what: impl Into<String>) {
        let what = what.into();
        log::info!("{what}");
        self.said = what;
    }

    /// Open the output if it is not open yet. False, with the reason said,
    /// if that could not be done.
    fn ready(&mut self) -> bool {
        if self.player.is_some() {
            return true;
        }
        if let Err(error) = sound::prepare() {
            // Not fatal: the output may open all the same, only as a sound
            // the silent switch and the lock screen stop.
            self.say(format!("The phone was not told this is music: {error}"));
        }
        match Player::open() {
            Ok(player) => {
                let output = player.snapshot().output;
                log::info!(
                    "output open: {} / {}, {} Hz, {} channels, {} bits{}",
                    output.host,
                    output.device,
                    output.rate,
                    output.channels,
                    output.bits,
                    if output.float { " float" } else { "" }
                );
                player.set_volume(self.level);
                self.player = Some(player);
                true
            }
            Err(error) => {
                self.say(format!("The sound output could not be opened: {error:#}"));
                false
            }
        }
    }

    fn play(&mut self) {
        if !self.ready() {
            return;
        }
        let Some(player) = &self.player else { return };
        // On an output that is gone, playing would wait for ever.
        if player.output_lost() {
            self.say("The output is lost. Open it again first.");
            return;
        }
        let file = self.place.cache.join("test-tone.wav");
        if let Err(error) = tone::write(&file, TONE) {
            self.say(format!("The tone could not be written to {}: {error}", file.display()));
            return;
        }
        match Audio::from_file(&file) {
            Ok(audio) => {
                player.play(audio, 0.0, 0.0);
                self.state = State::Playing;
                self.say("Playing the tone through the engine.");
            }
            Err(error) => self.say(format!("The engine could not read the tone: {error:#}")),
        }
    }

    fn pause_or_resume(&mut self) {
        let Some(player) = &self.player else { return };
        match self.state {
            State::Playing => {
                player.pause();
                self.state = State::Paused;
                self.say("Paused.");
            }
            State::Paused => {
                player.resume();
                self.state = State::Playing;
                self.say("Playing again.");
            }
            State::Idle => {}
        }
    }

    fn reopen(&mut self) {
        let Some(player) = &self.player else {
            self.say("There is no output open yet. Play first.");
            return;
        };
        match player.reopen_output() {
            Ok(()) => self.say("The output was opened again."),
            Err(error) => self.say(format!("The output could not be opened again: {error:#}")),
        }
    }

    /// One fact, as a name and what it is.
    fn fact(name: &'static str, value: String) -> impl IntoElement {
        div()
            .flex()
            .justify_between()
            .gap_4()
            .child(div().flex_none().text_color(rgb(DIM)).child(name))
            .child(div().text_right().child(value))
    }

    /// A button as the desktop app has them: a pill, filled where it is the
    /// thing to press.
    fn pill(id: &'static str, label: impl Into<gpui::SharedString>, filled: bool) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(px(48.))
            .px_5()
            .rounded_full()
            .font_weight(FontWeight::MEDIUM)
            .bg(rgb(if filled { PRIMARY } else { RAISED }))
            .text_color(rgb(if filled { ON_PRIMARY } else { ON_SURFACE }))
            .active(|style| style.opacity(0.7))
            .child(label.into())
    }
}

/// A slider's one value.
fn single(value: SliderValue) -> f32 {
    match value {
        SliderValue::Single(v) | SliderValue::Range(_, v) => v,
    }
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Render for Trial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let edges = window.insets().safe_area;
        // The phone's keyboard, when it is up, covers the bottom of the
        // screen. The page ends above it, and as it comes up the page is
        // scrolled so that the part being typed in is at the top of what is
        // left, where a keyboard never reaches.
        let keyboard = self.pretend_keyboard.unwrap_or(window.insets().ime.bottom);
        if keyboard != self.keyboard {
            log::info!("the keyboard covers {:.0} of the screen's {:.0}", f32::from(keyboard), f32::from(window.viewport_size().height));
            if keyboard > self.keyboard {
                self.page.scroll_to_top_of_item(KIT_PARTS);
            }
            self.keyboard = keyboard;
        }
        let typed = self.typed.read(cx).value().to_string();
        let level = self.level;
        let size = window.viewport_size();
        let snapshot = self.player.as_ref().map(|player| player.snapshot());
        let position = self.player.as_ref().map(|player| player.position()).unwrap_or_default();
        let lost = self.player.as_ref().is_some_and(|player| player.output_lost());

        let output = match &snapshot {
            Some(snapshot) => {
                let output = &snapshot.output;
                format!("{} · {} Hz · {} ch", output.host, output.rate, output.channels)
            }
            None => "not opened yet".into(),
        };
        let device = snapshot.as_ref().map(|snapshot| snapshot.output.device.clone()).unwrap_or_else(|| "-".into());
        let state = match self.state {
            State::Idle => "Stopped",
            State::Playing => "Playing",
            State::Paused => "Paused",
        };

        let facts = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded(px(20.))
            .bg(rgb(CARD))
            .text_sm()
            .child(Self::fact("Engine", format!("symphh-engine, as {}", symphh_engine::program::user_agent())))
            .child(Self::fact("Output", output))
            .child(Self::fact("Device", device))
            .child(Self::fact("State", format!("{state} · {} of {}", clock(position), clock(Duration::from_secs(TONE.into())))))
            .child(Self::fact("Output lost", if lost { "yes".into() } else { "no".into() }))
            .child(Self::fact(
                "Screen",
                format!(
                    "{:.0} × {:.0}, clear of top {:.0}, bottom {:.0}",
                    f32::from(size.width),
                    f32::from(size.height),
                    f32::from(edges.top),
                    f32::from(edges.bottom)
                ),
            ));

        let play = Self::pill("play", "Play the tone", self.state == State::Idle)
            .flex_1()
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                log::info!("play clicked at {:?}", event.position());
                this.play();
                cx.notify();
            }));
        let pause = Self::pill("pause", if self.state == State::Paused { "Resume" } else { "Pause" }, self.state != State::Idle)
            .flex_1()
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                log::info!("pause clicked at {:?}", event.position());
                this.pause_or_resume();
                cx.notify();
            }));
        let reopen = Self::pill("reopen", "Open the output again", lost).flex_1().on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
            log::info!("reopen clicked at {:?}", event.position());
            this.reopen();
            cx.notify();
        }));
        let taps = Self::pill("taps", format!("Taps: {}", self.taps), false).on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
            log::info!("taps clicked at {:?}", event.position());
            this.taps += 1;
            cx.notify();
        }));

        let kit = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(px(20.))
            .bg(rgb(CARD))
            .text_sm()
            .child(div().text_color(rgb(DIM)).child("GPUI Kit's parts"))
            .child(Input::new(&self.typed))
            .child(Self::fact("Typed", if typed.is_empty() { "nothing yet".into() } else { typed }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_none().text_color(rgb(DIM)).child(format!("Volume {:.0}%", level * 100.)))
                    .child(div().flex_1().child(Slider::new(&self.volume))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(Switch::new("switch").checked(self.switched).on_click(cx.listener(
                                |this, on: &bool, _, cx| {
                                    log::info!("switch turned {}", if *on { "on" } else { "off" });
                                    this.switched = *on;
                                    cx.notify();
                                },
                            )))
                            .child(if self.switched { "Switch: on" } else { "Switch: off" }),
                    )
                    .child(Button::new("kit-button").primary().label(format!("Kit button: {}", self.pressed)).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.pressed += 1;
                            log::info!("kit button pressed, {} times now", this.pressed);
                            cx.notify();
                        }),
                    )),
            );

        // Something to scroll, to feel how a list moves under a finger.
        let rows = (1..=40).map(|n| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .h(px(56.))
                .px_3()
                .rounded(px(14.))
                .when(n % 2 == 0, |row| row.bg(rgb(CARD)))
                .child(div().flex_none().size(px(40.)).rounded(px(9.)).bg(rgb(RAISED)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::MEDIUM).child(format!("Row {n}")))
                        .child(div().text_sm().text_color(rgb(DIM)).child("only here to be scrolled")),
                )
        });

        // One page that scrolls as a whole. `KIT_PARTS` says which of its
        // children the Kit's parts are: keep the two in step.
        let page = div()
            .id("page")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.page)
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().font_family("Gabarito").font_weight(FontWeight::MEDIUM).text_3xl().child("sympHH"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(DIM))
                            .child(format!("Test build {} · not the app yet", env!("CARGO_PKG_VERSION"))),
                    ),
            )
            .child(facts)
            .child(div().flex().gap_3().child(play).child(pause))
            .child(div().flex().gap_3().child(reopen).child(taps))
            .child(div().text_sm().text_color(rgb(if lost { WARNING } else { PRIMARY })).child(self.said.clone()))
            // A line of Japanese, as lyrics will be: 夜明けのうた.
            .child(div().text_color(rgb(DIM)).child("夜明けのうた　君の声が遠くで響く"))
            .child(kit)
            .child(div().flex().flex_col().gap_1().children(rows));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(SURFACE))
            .text_color(rgb(ON_SURFACE))
            .font_family("Rubik")
            .pt(edges.top + px(16.))
            .pb(edges.bottom.max(keyboard) + px(8.))
            .pl(edges.left + px(20.))
            .pr(edges.right + px(20.))
            .child(page)
    }
}

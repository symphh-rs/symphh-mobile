//! What is set for one song's lyrics: where they come from, and moving them so
//! that they fit the song. In a sheet that leaves the lines over it free: the
//! line that is heard can be tapped there.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::LyricsChoice;
use symphh_engine::library::LyricsTiming;

use super::Hub;
use super::setting::{self, Rows};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::slider::{self, Scale};
use crate::session::{Lyrics, Session, Translation};

const DELAY: Scale = Scale::new(-LyricsTiming::DELAY_MOST, LyricsTiming::DELAY_MOST, 0.1);
const SPEED: Scale = Scale::new(LyricsTiming::SPEED_LEAST, LyricsTiming::SPEED_MOST, 0.01);
/// How far the button goes back in the song, to hear a line again.
const AGAIN: f32 = 5.;

/// How high the sheet is over what the phone keeps at the bottom. Where the
/// times are all there is to set, it leaves more of the lines free.
pub fn high(session: &Session) -> Pixels {
    // Not by the row for the machine: that goes once it has translated, and
    // the lines would jump.
    px(if session.can_translate() || !places_for(session).is_empty() { 428. } else { 368. })
}

/// Whether there is anything in the sheet to set for the lyrics as they are.
pub fn is_of_use(session: &Session) -> bool {
    session.lyrics_timed() || session.can_translate_by_machine() || !places_for(session).is_empty()
}

/// Where the playing song's lyrics can be taken from.
fn places_for(session: &Session) -> Vec<(&'static str, LyricsChoice)> {
    places(session.lyrics_choice(), session.lyrics_own, session.settings.auto_fetch)
}

/// Where a song's lyrics can be taken from. `own`: it has some of its own.
/// `fetches`: missing ones are looked for online without being asked for. Then
/// a song that has none leaves nothing to choose.
fn places(chosen: LyricsChoice, own: bool, fetches: bool) -> Vec<(&'static str, LyricsChoice)> {
    if chosen == LyricsChoice::Auto && !own && fetches {
        return Vec::new();
    }
    let all = [("Automatic", LyricsChoice::Auto), ("Its own", LyricsChoice::Provided), ("Online", LyricsChoice::Online)];
    all.into_iter().filter(|(_, place)| *place != LyricsChoice::Provided || own || chosen == *place).collect()
}

/// Where the lyrics on the screen are from, or why they are not from where
/// they were to be. `online` is nothing while there are none.
fn came_from(chosen: LyricsChoice, online: Option<bool>) -> Option<&'static str> {
    Some(match (online?, chosen) {
        (true, LyricsChoice::Provided) => "It has none",
        (true, _) => "LRCLIB",
        (false, LyricsChoice::Online) => "None online",
        (false, _) => "The song",
    })
}

pub struct TimingSheet {
    rows: Rows,
}

impl TimingSheet {
    pub fn new(hub: Hub, cx: &mut Context<Self>) -> Self {
        cx.observe(&hub.session, |_, _, cx| cx.notify()).detach();
        Self { rows: Rows::new(hub) }
    }

    fn time(&self, timing: LyricsTiming, save: bool, cx: &mut App) {
        self.rows.hub.session.update(cx, |session, cx| session.time_lyrics(timing, save, cx));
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
                let mut timing = this.rows.hub.session.read(cx).lyric_timing;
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

    /// Where the lyrics come from, if there is a choice.
    fn draw_places(&self, session: &Session, p: Palette) -> Option<Div> {
        let (chosen, places) = (session.lyrics_choice(), places_for(session));
        (!places.is_empty()).then(|| {
            let pills = self.rows.pills("lyrics-from", &places, chosen, false, p, |session, place, cx| session.choose_lyrics(place, cx));
            let about = came_from(chosen, session.lyrics_online).map(Into::into);
            setting::row("Lyrics from", about, Some(pills.into_any_element()), p).text_size(px(15.))
        })
    }

    /// A machine's English, where there is none or only the lyrics of a
    /// version that may be another.
    fn draw_machine(&self, session: &Session, p: Palette) -> Option<Stateful<Div>> {
        let about = match session.translation {
            Translation::Working => "Looking for English",
            Translation::FromLyrics => "By MyMemory, in place of the lyrics from LRCLIB",
            _ => "By MyMemory, without looking for English lyrics",
        };
        session.can_translate_by_machine().then(|| {
            let icon = parts::icon(Lucide::Languages, 20., p.on_surface_variant).into_any_element();
            setting::row("Translate by machine", Some(about.into()), Some(icon), p)
                .id("by-machine")
                .text_size(px(15.))
                .active(|row| row.opacity(0.7))
                .on_click(self.rows.tapped(|session, cx| session.toggle_translation(true, cx)))
        })
    }
}

impl Render for TimingSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut p = cx.m3();
        if p.surface_container == p.surface {
            // In the black theme the sheet has the colour that tracks have.
            p.surface_container_high = p.surface_container_highest;
        }
        let session = self.rows.hub.session.read(cx);
        let (timing, timed, goes) = (session.lyric_timing, session.lyrics_timed(), session.is_going());
        let said = match &session.lyrics {
            Lyrics::Ready(_) if timed => "Tap the line you hear, or move them here.",
            Lyrics::Ready(_) => "These lyrics have no times to move.",
            Lyrics::Unloaded | Lyrics::Loading => "Looking for lyrics",
            Lyrics::Missing => "No lyrics found",
            Lyrics::Failed => "The lyrics could not be fetched",
        };
        let (places, machine) = (self.draw_places(session, p), self.draw_machine(session, p));
        let chosen = (places.is_some() || machine.is_some()).then(|| v_flex().children(places).children(machine));
        let bar = |id: &'static str, scale: Scale, value: f32, set: fn(&mut LyricsTiming, f32)| {
            let session = self.rows.hub.session.clone();
            slider::bar(id, &self.rows.grips, scale, value, p, move |value, lifted, _, cx| {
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
                            .child(parts::headline("This song's lyrics", 21.))
                            .child(parts::quiet(said, p).truncate()),
                    )
                    .child(parts::icon_button("again", Lucide::RotateCcw, p.on_surface, p).on_click(cx.listener(|this, _, _, cx| {
                        this.rows.hub.session.update(cx, |session, cx| session.jump(-AGAIN, cx));
                    })))
                    .child(
                        parts::icon_button("timing-play", if goes { Lucide::Pause } else { Lucide::Play }, p.on_primary, p)
                            .bg(p.primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.rows.hub.session.update(cx, |session, cx| session.toggle(cx));
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .gap(px(12.))
                    .children(chosen)
                    .child(
                        v_flex()
                            .gap(px(12.))
                            .when(!timed, |all| all.opacity(0.4))
                            .child(v_flex().child(self.part("Delay", timing.delay_label(), timing.delay_hint(), p)).child(delay))
                            .child(v_flex().child(self.part("Speed", timing.speed_label(), timing.speed_hint().into(), p)).child(speed)),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(10.))
                    .child(parts::pill("timing-reset", None, "Reset", false, p).on_click(self.rows.tapped(|session, cx| session.reset_lyrics(cx))))
                    .child(parts::pill("timing-done", None, "Done", true, p).on_click({
                        let hub = self.rows.hub.clone();
                        move |_, _, cx| hub.close_sheet(cx)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{LyricsChoice, came_from, places};

    #[test]
    fn only_places_that_can_differ_are_offered() {
        let offered = |chosen, own, fetches| places(chosen, own, fetches).into_iter().map(|(_, place)| place).collect::<Vec<_>>();
        use LyricsChoice::{Auto, Online, Provided};
        assert_eq!(offered(Auto, true, true), [Auto, Provided, Online]);
        assert_eq!(offered(Auto, true, false), [Auto, Provided, Online]);
        assert_eq!(offered(Auto, false, false), [Auto, Online], "nothing was looked for online yet");
        assert!(offered(Auto, false, true).is_empty(), "it was, and there is nothing else");
        // What was chosen can always be taken back.
        assert_eq!(offered(Provided, false, true), [Auto, Provided, Online]);
        assert_eq!(offered(Online, false, true), [Auto, Online]);
    }

    #[test]
    fn lyrics_from_elsewhere_than_chosen_say_why() {
        assert_eq!(came_from(LyricsChoice::Online, Some(true)), Some("LRCLIB"));
        assert_eq!(came_from(LyricsChoice::Online, Some(false)), Some("None online"));
        assert_eq!(came_from(LyricsChoice::Provided, Some(true)), Some("It has none"));
        assert_eq!(came_from(LyricsChoice::Auto, Some(false)), Some("The song"));
    }
}

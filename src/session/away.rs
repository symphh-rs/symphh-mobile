//! What goes on while nobody looks at the app: headphones come and go, the
//! network changes, and the music is to stop once somebody has fallen asleep.

use std::time::{Duration, Instant};

use gpui_kit::Context;
use serde::{Deserialize, Serialize};
use symphh_engine::equaliser::Band;
use symphh_engine::player::Effects;

use super::Session;
use crate::phone::{self, Ears};

/// Headphones that have just come are not heard yet, and the music would
/// begin on the speaker.
const SETTLED: Duration = Duration::from_secs(1);
/// How long after headphones went the output may still stop because of it.
const MOVING: Duration = Duration::from_secs(4);

/// When the music is to stop by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sleep {
    #[default]
    Never,
    At(Instant),
    AfterSong,
}

/// How a pair of headphones was set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tuned {
    /// Of the headphones. Empty for the phone's own speaker.
    pub name: String,
    pub on: bool,
    pub gains: [f32; 10],
    pub preamp: f32,
    pub balance: f32,
    /// Bands that stand anywhere, and whether they are the ones that count.
    #[serde(default)]
    pub bands: Vec<Band>,
    #[serde(default)]
    pub parametric: bool,
}

impl Tuned {
    fn of(name: String, effects: &Effects) -> Self {
        Self {
            name,
            on: effects.eq_on,
            gains: effects.eq,
            preamp: effects.preamp,
            balance: effects.balance,
            bands: effects.bands.clone(),
            parametric: effects.parametric,
        }
    }

    fn set(&self, effects: &mut Effects) {
        (effects.eq_on, effects.eq) = (self.on, self.gains);
        (effects.preamp, effects.balance) = (self.preamp, self.balance);
        (effects.parametric, effects.bands) = (self.parametric, self.bands.clone());
    }
}

/// Where the sound goes, and what follows from its last change.
#[derive(Default)]
pub(super) struct Hearing {
    /// Not known until the phone has said so for the first time.
    ears: Option<Ears>,
    name: Option<String>,
    /// The music stopped because headphones were pulled out.
    pub stopped: bool,
    /// They were, and the music is to go on without them.
    moves: Option<Instant>,
    /// The music stopped because the phone's volume was put at nothing.
    pub silenced: bool,
}

/// Whether headphones that came start the music. `stopped`: it stopped when
/// some went.
fn starts(ears: Ears, stopped: bool, when_back: bool, by_bluetooth: bool) -> bool {
    match ears {
        Ears::None => false,
        Ears::Cable => when_back && stopped,
        Ears::Bluetooth => by_bluetooth || (when_back && stopped),
    }
}

impl Session {
    // ---- Headphones ------------------------------------------------------

    /// What the sound goes to now, by name.
    pub fn ears(&self) -> String {
        match (&self.hearing.name, self.hearing.ears) {
            (Some(name), _) => name.clone(),
            (None, Some(Ears::Cable)) => "Wired headphones".into(),
            (None, Some(Ears::Bluetooth)) => "Bluetooth headphones".into(),
            (None, _) => "The phone's speaker".into(),
        }
    }

    /// The same, once the phone has said what it is.
    pub(super) fn ears_known(&self) -> Option<String> {
        self.hearing.ears.map(|_| self.ears())
    }

    pub(super) fn by_bluetooth(&self) -> bool {
        self.hearing.ears == Some(Ears::Bluetooth)
    }

    /// The phone's volume was put at nothing, or up from there.
    pub(super) fn silence(&mut self, silent: bool, cx: &mut Context<Self>) {
        if !self.own.silence_pauses {
            return;
        }
        if silent && self.is_going() {
            self.be_quiet(cx);
            self.hearing.silenced = true;
        } else if !silent && self.hearing.silenced {
            self.go_on(cx);
        }
    }

    /// Pause, without anybody having asked for it. In a group the others play on.
    fn be_quiet(&mut self, cx: &mut Context<Self>) {
        if !self.rest_together() {
            self.set_playing(false, cx);
        }
    }

    /// And go on. The group may have been paused by now, and then it stays so.
    pub(super) fn go_on(&mut self, cx: &mut Context<Self>) {
        self.hearing.silenced &= !self.shares();
        if !self.come_back_together() {
            self.set_playing(true, cx);
        }
    }

    /// The name that their equaliser is kept under.
    fn ears_key(&self) -> String {
        if self.hearing.ears.unwrap_or_default() == Ears::None { String::new() } else { self.ears() }
    }

    /// They were pulled out, or went out of reach.
    pub(super) fn ears_went(&mut self, cx: &mut Context<Self>) {
        if !self.own.unplug_pauses {
            self.hearing.moves = Some(Instant::now());
            return;
        }
        self.interrupted = false;
        // It may be said twice for one pull.
        let stopped = self.is_going() || self.company.goes_along() || self.sits_out() || self.hearing.stopped;
        self.halt(cx);
        self.deck.output_stopped();
        self.hearing.stopped = stopped;
    }

    /// Whether an output that has just stopped did so because the headphones
    /// went, with the music to go on.
    pub(super) fn moves_on(&mut self) -> bool {
        self.hearing.moves.take().is_some_and(|since| since.elapsed() < MOVING)
    }

    pub(super) fn ears_are(&mut self, ears: Ears, cx: &mut Context<Self>) {
        let was = (self.hearing.ears.replace(ears), std::mem::replace(&mut self.hearing.name, phone::headphones()));
        if was == (self.hearing.ears, self.hearing.name.clone()) {
            return;
        }
        self.tune_to_ears(cx);
        cx.notify();
        let own = &self.own;
        // Those that were there when the app started start nothing.
        if was.0.is_none() || !starts(ears, self.hearing.stopped, own.plug_plays, own.bluetooth_plays) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLED).await;
            this.update(cx, |this, cx| {
                if this.hearing.ears == Some(ears) {
                    this.go_on(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // ---- The equaliser for each ------------------------------------------

    /// Set the equaliser as it was the last time with what is in now.
    fn tune_to_ears(&mut self, cx: &mut Context<Self>) {
        if !self.own.per_ears {
            return;
        }
        let key = self.ears_key();
        if let Some(tuned) = self.own.tuned.iter().find(|tuned| tuned.name == key).cloned() {
            self.change_settings(|settings| tuned.set(&mut settings.playback.effects), cx);
        }
    }

    /// Note how the equaliser is set for what is in now. Saved with the rest.
    pub(super) fn note_tuning(&mut self) {
        if !self.own.per_ears {
            return;
        }
        let now = Tuned::of(self.ears_key(), &self.settings.playback.effects);
        match self.own.tuned.iter_mut().find(|tuned| tuned.name == now.name) {
            Some(tuned) => *tuned = now,
            None => self.own.tuned.push(now),
        }
    }

    /// Keep an equaliser for each pair of headphones from here on, or one for
    /// all.
    pub fn tune_each(&mut self, on: bool, cx: &mut Context<Self>) {
        self.try_own(|own| own.per_ears = on, cx);
        self.note_tuning();
        self.write_settings(cx);
    }

    // ---- The sleep timer -------------------------------------------------

    pub fn sleep(&self) -> Sleep {
        self.sleep
    }

    /// Stop the music after this many minutes.
    pub fn sleep_in(&mut self, minutes: u64, cx: &mut Context<Self>) {
        self.sleep = Sleep::At(Instant::now() + Duration::from_secs(minutes * 60));
        cx.notify();
    }

    pub fn sleep_after_song(&mut self, cx: &mut Context<Self>) {
        self.sleep = Sleep::AfterSong;
        cx.notify();
    }

    pub fn stay_awake(&mut self, cx: &mut Context<Self>) {
        self.sleep = Sleep::Never;
        cx.notify();
    }

    /// Whether it is time, looked at with every tick.
    pub(super) fn look_at_clock(&mut self, cx: &mut Context<Self>) {
        let Sleep::At(when) = self.sleep else { return };
        if Instant::now() < when {
            return;
        }
        if self.own.sleep_finishes && self.is_going() {
            self.sleep_after_song(cx);
        } else {
            self.stay_awake(cx);
            self.be_quiet(cx);
        }
    }
}

/// How long until then, as a person would say it.
pub fn said_sleep(sleep: Sleep, now: Instant) -> String {
    match sleep {
        Sleep::Never => "Off".into(),
        Sleep::AfterSong => "After this song".into(),
        Sleep::At(when) => match when.saturating_duration_since(now).as_secs().div_ceil(60) {
            0 | 1 => "In a minute".into(),
            minutes => format!("In {minutes} minutes"),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use symphh_engine::equaliser::Band;
    use symphh_engine::player::Effects;

    use super::{Sleep, Tuned, said_sleep, starts};
    use crate::phone::Ears;

    #[test]
    fn a_cable_starts_only_what_it_stopped() {
        assert!(starts(Ears::Cable, true, true, true));
        assert!(!starts(Ears::Cable, false, true, true));
        assert!(!starts(Ears::Cable, true, false, true));
        assert!(!starts(Ears::None, true, true, true));
    }

    #[test]
    fn bluetooth_starts_by_either_of_its_switches() {
        assert!(starts(Ears::Bluetooth, false, false, true));
        assert!(starts(Ears::Bluetooth, true, true, false));
        assert!(!starts(Ears::Bluetooth, false, true, false));
    }

    #[test]
    fn a_tuning_comes_back_as_it_was() {
        let mut effects = Effects { eq_on: true, preamp: -4., balance: 0.5, ..Default::default() };
        effects.eq[3] = 6.;
        (effects.parametric, effects.bands) = (true, vec![Band::peak(3000., -2., 1.4)]);
        let tuned = Tuned::of("IEM".into(), &effects);
        let mut other = Effects { mono: true, ..Default::default() };
        tuned.set(&mut other);
        assert_eq!(other, Effects { mono: true, ..effects });
    }

    #[test]
    fn the_time_left_is_said_in_minutes() {
        let now = Instant::now();
        let at = |secs| said_sleep(Sleep::At(now + Duration::from_secs(secs)), now);
        assert_eq!([at(1800), at(1741), at(1740), at(60), at(3)], [
            "In 30 minutes",
            "In 30 minutes",
            "In 29 minutes",
            "In a minute",
            "In a minute"
        ]);
        // One that is past is about to be noticed.
        assert_eq!(said_sleep(Sleep::At(now), now + Duration::from_secs(5)), "In a minute");
    }
}

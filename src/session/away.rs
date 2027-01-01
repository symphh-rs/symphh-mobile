//! What goes on while nobody looks at the app: headphones come and go, the
//! network changes, and the music is to stop once somebody has fallen asleep.

use std::time::{Duration, Instant};

use gpui_kit::Context;
use serde::{Deserialize, Serialize};
use symphh_engine::channels::Crossfeed;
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
    /// With the song that is on, or with one further on: 1 is the one that is.
    AfterSongs(u32),
}

impl Sleep {
    /// A song has played to its end. Whether the music ends with it, and the
    /// timer is over.
    pub(super) fn count_song(&mut self) -> bool {
        match *self {
            Sleep::AfterSongs(0 | 1) => {
                *self = Sleep::Never;
                true
            }
            Sleep::AfterSongs(songs) => {
                *self = Sleep::AfterSongs(songs - 1);
                false
            }
            Sleep::Never | Sleep::At(_) => false,
        }
    }

    /// How many seconds of music are left before the timer ends it, where that
    /// is known by now. `song` are those left of the playing song, and `passed`
    /// those of its end that the next one sounds over. `finishes`: a song that
    /// is on when the time comes plays to its end.
    fn left(self, now: Instant, finishes: bool, song: Option<f32>, passed: f32) -> Option<f32> {
        match self {
            Sleep::Never => None,
            Sleep::At(when) => {
                let left = when.saturating_duration_since(now).as_secs_f32();
                if finishes { song.filter(|song| song - passed >= left) } else { Some(left) }
            }
            Sleep::AfterSongs(songs) => song.filter(|_| songs <= 1),
        }
    }
}

/// The music getting quieter before the sleep timer ends it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Nightfall {
    /// The most seconds that were left. It never takes longer than those, so
    /// that it begins at full level however late the timer was set.
    most: f32,
    /// Somebody pressed play or went to another song in the middle of it.
    /// They are awake, and the music is as loud as ever until the timer ends.
    stirred: bool,
}

impl Nightfall {
    /// How loud the music is to be, with so many seconds left of a fade that
    /// takes `secs`.
    fn level(&mut self, left: Option<f32>, secs: u32) -> f32 {
        let Some(left) = left else { return 1. };
        self.most = self.most.max(left);
        if self.stirred { 1. } else { faded(left, self.most.min(secs as f32)) }
    }

    fn stir(&mut self, left: Option<f32>, secs: u32) {
        if self.level(left, secs) < 1. {
            self.stirred = true;
        }
    }
}

/// How loud the music is `left` seconds before the end of a fade that takes
/// `secs`. The square of what is left: an even way down for the ear.
fn faded(left: f32, secs: f32) -> f32 {
    if secs > 0. { (left / secs).clamp(0., 1.).powi(2) } else { 1. }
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
    /// 1.0 is as songs come, and 0.0 would be mono.
    #[serde(default = "as_it_came")]
    pub width: f32,
    /// How much of the other side each ear hears.
    #[serde(default)]
    pub crossfeed: Crossfeed,
    /// In decibels, and there also without the equaliser.
    #[serde(default)]
    pub bass: f32,
    #[serde(default)]
    pub treble: f32,
    /// Bands that stand anywhere, and whether they are the ones that count.
    #[serde(default)]
    pub bands: Vec<Band>,
    #[serde(default)]
    pub parametric: bool,
}

fn as_it_came() -> f32 {
    1.
}

impl Tuned {
    fn of(name: String, effects: &Effects) -> Self {
        Self {
            name,
            on: effects.eq_on,
            gains: effects.eq,
            preamp: effects.preamp,
            balance: effects.balance,
            width: effects.width,
            crossfeed: effects.crossfeed,
            bass: effects.bass,
            treble: effects.treble,
            bands: effects.bands.clone(),
            parametric: effects.parametric,
        }
    }

    fn set(&self, effects: &mut Effects) {
        (effects.eq_on, effects.eq) = (self.on, self.gains);
        (effects.preamp, effects.balance, effects.width) = (self.preamp, self.balance, self.width);
        effects.crossfeed = self.crossfeed;
        (effects.bass, effects.treble) = (self.bass, self.treble);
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
            self.set_playing(false, cx);
            self.hearing.silenced = true;
        } else if !silent && self.hearing.silenced {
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
        let stopped = self.is_going() || self.company.goes_along() || self.hearing.stopped;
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

    fn set_sleep(&mut self, sleep: Sleep, cx: &mut Context<Self>) {
        self.sleep = sleep;
        self.nightfall = Nightfall::default();
        cx.notify();
    }

    /// Stop the music after this many minutes.
    pub fn sleep_in(&mut self, minutes: u64, cx: &mut Context<Self>) {
        self.set_sleep(Sleep::At(Instant::now() + Duration::from_secs(minutes * 60)), cx);
    }

    /// Stop it after this many songs, the one that is on among them.
    pub fn sleep_after(&mut self, songs: u32, cx: &mut Context<Self>) {
        self.set_sleep(Sleep::AfterSongs(songs.max(1)), cx);
    }

    pub fn stay_awake(&mut self, cx: &mut Context<Self>) {
        self.set_sleep(Sleep::Never, cx);
    }

    fn sleep_left(&self) -> Option<f32> {
        let song = (self.length() > 0.).then(|| self.song_left());
        self.sleep.left(Instant::now(), self.own.sleep_finishes, song, self.passed_over())
    }

    /// Somebody pressed play or went to another song.
    pub(super) fn stir(&mut self) {
        let left = self.sleep_left();
        self.nightfall.stir(left, self.own.sleep_fade);
    }

    /// Have the music go on without anybody having touched it, as after a call.
    /// If it was on its way down for the night, it still is.
    pub(super) fn go_on(&mut self, cx: &mut Context<Self>) {
        let nightfall = self.nightfall;
        self.set_playing(true, cx);
        self.nightfall = nightfall;
    }

    /// Another song is on. Where the music ends with a song, its end is the
    /// one that counts now.
    pub(super) fn sleep_through(&mut self) {
        if matches!(self.sleep, Sleep::AfterSongs(_)) || self.own.sleep_finishes {
            self.nightfall = Nightfall::default();
        }
    }

    /// Turn the music down before the timer ends it, with every tick, and up
    /// again once it has stopped.
    pub(super) fn fade_to_sleep(&mut self) {
        // Until the player has done what it was told, a pause say, the music
        // may still sound.
        if self.deck.said().is_none() || (self.sleep != Sleep::Never && !self.is_going()) {
            return;
        }
        let left = self.sleep_left();
        self.deck.set_level(self.nightfall.level(left, self.own.sleep_fade));
    }

    /// Whether it is time, looked at with every tick.
    pub(super) fn look_at_clock(&mut self, cx: &mut Context<Self>) {
        let Sleep::At(when) = self.sleep else { return };
        if Instant::now() < when {
            return;
        }
        if self.own.sleep_finishes && self.is_going() {
            // The music may be on its way down to the song's end already.
            self.sleep = Sleep::AfterSongs(1);
            cx.notify();
        } else {
            self.stay_awake(cx);
            self.set_playing(false, cx);
            // A call or headphones may have stopped it before. It is not to go
            // on after them now.
            self.interrupted = false;
            self.hearing.stopped = false;
        }
    }
}

/// How long until then, as a person would say it.
pub fn said_sleep(sleep: Sleep, now: Instant) -> String {
    match sleep {
        Sleep::Never => "Off".into(),
        Sleep::AfterSongs(0 | 1) => "After this song".into(),
        Sleep::AfterSongs(songs) => format!("After {songs} songs"),
        Sleep::At(when) => match when.saturating_duration_since(now).as_secs().div_ceil(60) {
            0 | 1 => "In a minute".into(),
            minutes => format!("In {minutes} minutes"),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use symphh_engine::channels::Crossfeed;
    use symphh_engine::equaliser::Band;
    use symphh_engine::player::Effects;

    use super::{Nightfall, Sleep, Tuned, faded, said_sleep, starts};
    use crate::phone::Ears;
    use crate::session::along::tests::along_with_sam;
    use crate::session::tests::with_session;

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
        let mut effects = Effects { eq_on: true, preamp: -4., balance: 0.5, width: 1.35, bass: 3.5, treble: -2., ..Default::default() };
        effects.eq[3] = 6.;
        (effects.parametric, effects.bands) = (true, vec![Band::peak(3000., -2., 1.4)]);
        effects.crossfeed = Crossfeed::Medium;
        let tuned = Tuned::of("IEM".into(), &effects);
        let mut other = Effects { mono: true, ..Default::default() };
        tuned.set(&mut other);
        assert_eq!(other, Effects { mono: true, ..effects });
        let kept = serde_json::to_string(&tuned).unwrap();
        assert_eq!(serde_json::from_str::<Tuned>(&kept).unwrap(), tuned);
    }

    #[test]
    fn a_tuning_from_before_leaves_the_sound_as_it_was() {
        let kept = r#"{"name":"IEM","on":true,"gains":[1,0,0,0,0,0,0,0,0,0],"preamp":-2,"balance":0}"#;
        let tuned: Tuned = serde_json::from_str(kept).expect("one from the version before");
        let mut effects = Effects::default();
        tuned.set(&mut effects);
        let mut eq = [0.; 10];
        eq[0] = 1.;
        assert_eq!(effects, Effects { eq_on: true, eq, preamp: -2., ..Default::default() });
    }

    #[test]
    fn the_music_ends_with_the_last_of_the_songs() {
        let mut sleep = Sleep::AfterSongs(3);
        assert_eq!([sleep.count_song(), sleep.count_song()], [false, false]);
        assert_eq!(sleep, Sleep::AfterSongs(1));
        assert!(sleep.count_song());
        assert_eq!((sleep, sleep.count_song()), (Sleep::Never, false));
        let mut at = Sleep::At(Instant::now());
        assert!(!at.count_song() && at != Sleep::Never, "that one goes by the clock");
    }

    #[test]
    fn what_is_left_goes_by_the_clock_or_by_the_song() {
        let now = Instant::now();
        let left = |sleep: Sleep, finishes, song| sleep.left(now, finishes, song, 5.);
        let at = Sleep::At(now + Duration::from_secs(40));
        assert_eq!(left(Sleep::Never, true, Some(100.)), None);
        assert_eq!(left(at, false, Some(100.)), Some(40.));
        assert_eq!(left(at, true, Some(100.)), Some(100.), "this song is on by then, and plays to its end");
        assert_eq!(left(at, true, Some(45.)), Some(45.));
        assert_eq!(left(at, true, Some(44.)), None, "by then the next one sounds over its end");
        assert_eq!(left(at, true, None), None, "nobody knows how long it is");
        assert_eq!(left(Sleep::AfterSongs(1), false, Some(100.)), Some(100.));
        assert_eq!(left(Sleep::AfterSongs(2), false, Some(100.)), None, "another one follows");
    }

    #[test]
    fn the_music_fades_until_the_timer_ends() {
        assert_eq!([60., 30., 15., 7.5, 0.].map(|left| faded(left, 30.)), [1., 1., 0.25, 0.0625, 0.]);
        assert_eq!([0., 5.].map(|left| faded(left, 0.)), [1., 1.], "it is off");
    }

    #[test]
    fn a_fade_longer_than_the_time_left_begins_at_full_level() {
        let mut night = Nightfall::default();
        let level = [60., 30., 0.].map(|left| night.level(Some(left), 300));
        assert_eq!(level, [1., 0.25, 0.]);
    }

    #[test]
    fn whoever_is_awake_hears_the_music_at_full_level() {
        let mut night = Nightfall::default();
        assert_eq!(night.level(Some(100.), 30), 1.);
        night.stir(Some(50.), 30);
        assert_eq!(night.level(Some(15.), 30), 0.25, "nothing was fading when they were");
        night.stir(Some(15.), 30);
        assert_eq!([14., 1.].map(|left| night.level(Some(left), 30)), [1., 1.]);
        assert_eq!(night.level(None, 30), 1.);
    }

    #[test]
    fn listening_along_the_music_goes_on_down_until_somebody_here_presses_play() {
        with_session("away-along", |session, cx| {
            along_with_sam(session, cx);
            session.sleep_after(1, cx);
            let left = session.sleep_left().expect("it ends with this song");
            // In the middle of it, as if the fade had begun a while ago.
            session.own.sleep_fade = left as u32 * 2;
            session.nightfall.most = left * 2.;
            session.go_on(cx);
            assert!(!session.nightfall.stirred, "a call was over");
            session.set_playing(true, cx);
            assert!(session.nightfall.stirred, "somebody is awake");
        });
    }

    #[test]
    fn what_is_left_of_their_song_goes_by_their_speed() {
        with_session("away-speed", |session, cx| {
            session.settings.playback.speed = 2.;
            along_with_sam(session, cx);
            assert_eq!(session.song_left(), 200., "Sam plays it as it is");
            session.leave_along(cx);
            assert_eq!(session.song_left(), 79., "one's own, 42 seconds in and twice as fast");
        });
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
        assert_eq!([1, 2, 50].map(|songs| said_sleep(Sleep::AfterSongs(songs), now)), ["After this song", "After 2 songs", "After 50 songs"]);
        // One that is past is about to be noticed.
        assert_eq!(said_sleep(Sleep::At(now), now + Duration::from_secs(5)), "In a minute");
    }
}

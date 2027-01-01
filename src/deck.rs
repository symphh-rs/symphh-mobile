//! The engine's player on a thread of its own.
//!
//! Two of the player's calls, playing and seeking, wait for the phone's sound
//! output to read on, and never come back when it has stopped. A call can stop
//! it, and so can headphones being pulled out. Made on the thread that draws,
//! such a call would freeze the app for good. So everything the player is told
//! goes through here in order, and what it says of itself is written down for
//! the rest of the app to read at any time.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use symphh_engine::player::{Audio, Effects, Player, Snapshot};

/// How long nothing has to play before the output is closed. Not at once, so
/// that seeking about in a paused song does not open and close it each time.
const REST: Duration = Duration::from_millis(400);

/// How long the thread waits between two steps of the level.
const STEP: u64 = 5;

/// The level `secs` after it was at `at`, on its way `to` another. All the way
/// up or down takes about half a second, and it comes to rest gently.
fn glided(at: f32, to: f32, secs: f32) -> f32 {
    let most = secs * 2.5;
    let step = ((to - at) * (1. - (-secs * 12.).exp())).clamp(-most, most);
    if (to - at - step).abs() < 0.0005 { to } else { at + step }
}

enum Order {
    Play { audio: Audio, gain: f32, blend: f32, at: Option<Duration>, paused: bool },
    LineUp { audio: Audio, gain: f32 },
    /// Fades are in seconds, and 0 is none.
    Pause { fade: f32 },
    Resume { fade: f32 },
    Stop,
    /// Silence until a song that is on its way comes.
    Await,
    Seek(Duration),
    /// How long going to another song and jumping within one fade.
    Cuts(f32, f32),
    Effects(Effects),
    /// The speed, and whether the pitch is kept at it.
    Speed(f32, bool),
    /// How many semitones from their own key songs play.
    Key(f32),
    Volume(f32),
    /// The levelling of the playing song and, if there is one, of the song
    /// lined up behind it, in decibels.
    Gains(f32, Option<f32>),
    /// The phone has stopped the output: open it again before the next sound.
    OutputStopped,
}

/// What the player last said of itself.
#[derive(Clone, Debug)]
pub struct Said {
    /// The last order that had been carried out by then.
    done: u64,
    /// Whether there is an output to play on. False until the first song.
    pub open: bool,
    /// The output went away, or was closed in a pause: nothing is heard until
    /// it is opened again.
    pub lost: bool,
    /// The songs it holds: the playing one, and one lined up behind it.
    pub loaded: usize,
    /// The song has run out, or none was given.
    pub finished: bool,
    /// The playing song's own sample rate.
    pub rate: Option<u32>,
    /// The song is silent for now: the rest of it has yet to arrive.
    pub waiting: bool,
    /// All that came of the song has been played, and no more will come.
    pub broken: bool,
    /// Whether the output's sound can be stretched, which another key needs.
    stretches: bool,
    position: Duration,
    read: Instant,
    moving: bool,
    speed: f32,
}

impl Said {
    fn nothing() -> Self {
        Self {
            done: 0,
            open: false,
            lost: false,
            loaded: 0,
            finished: true,
            rate: None,
            waiting: false,
            broken: false,
            stretches: true,
            position: Duration::ZERO,
            read: Instant::now(),
            moving: false,
            speed: 1.,
        }
    }

    /// How far into the song the sound is by now.
    pub fn position(&self) -> Duration {
        if !self.moving {
            return self.position;
        }
        // It moves on between two looks. Not for long, though: if the thread
        // has not looked for a while, the sound may be stuck too.
        let since = self.read.elapsed().min(Duration::from_millis(250));
        self.position + since.mul_f32(self.speed)
    }
}

/// The newest samples of the sound and their rate, for the visualiser.
type Samples = (Vec<f32>, u32);

/// An order that takes longer than this will never be carried out.
const STUCK: Duration = Duration::from_secs(8);

pub struct Deck {
    orders: Sender<(u64, Order)>,
    given: u64,
    /// When the last order was given.
    given_at: Instant,
    said: Arc<Mutex<Said>>,
    troubles: Arc<Mutex<Vec<String>>>,
    watched: Arc<AtomicBool>,
    samples: Arc<Mutex<Samples>>,
    inspected: Arc<AtomicBool>,
    snapshot: Arc<Mutex<Option<Snapshot>>>,
    level: Arc<AtomicU32>,
}

impl Deck {
    /// Start the thread. The phone's output is opened with the first song.
    pub fn start(effects: Effects, speed: f32, keep_pitch: bool, key: f32, volume: f32, cuts: (f32, f32)) -> Self {
        let (orders, waiting) = channel();
        let said = Arc::new(Mutex::new(Said::nothing()));
        let (troubles, watched, samples) =
            (Arc::<Mutex<Vec<String>>>::default(), Arc::<AtomicBool>::default(), Arc::<Mutex<Samples>>::default());
        let (inspected, snapshot) = (Arc::<AtomicBool>::default(), Arc::<Mutex<Option<Snapshot>>>::default());
        let level = Arc::new(AtomicU32::new(1f32.to_bits()));
        let runner = Runner {
            player: None,
            effects,
            speed,
            keep_pitch,
            key,
            stretches: true,
            volume,
            cuts,
            level: 1.,
            level_to: level.clone(),
            stepped: Instant::now(),
            pause_at: None,
            paused: true,
            stopped: false,
            lost_since: None,
            seek_to: None,
            awaits: false,
            rests: None,
            done: 0,
            said: said.clone(),
            troubles: troubles.clone(),
            watched: watched.clone(),
            samples: samples.clone(),
            inspected: inspected.clone(),
            snapshot: snapshot.clone(),
        };
        let started = std::thread::Builder::new().name("deck".into()).spawn(move || runner.run(waiting));
        if let Err(err) = started {
            log::error!("the thread for the sound did not start: {err}");
        }
        Self { orders, given: 0, given_at: Instant::now(), said, troubles, watched, samples, inspected, snapshot, level }
    }

    fn order(&mut self, order: Order) {
        self.given += 1;
        self.given_at = Instant::now();
        if self.orders.send((self.given, order)).is_err() {
            log::error!("the thread for the sound has stopped");
        }
    }

    /// Start a song, replacing whatever plays; over it, when `blend` seconds
    /// are given. `at` is where in it to begin. `paused`: have it ready only.
    pub fn play(&mut self, audio: Audio, gain: f32, blend: f32, at: Option<Duration>, paused: bool) {
        self.order(Order::Play { audio, gain, blend, at, paused });
    }

    /// Have a song follow the playing one with no gap.
    pub fn line_up(&mut self, audio: Audio, gain: f32) {
        self.order(Order::LineUp { audio, gain });
    }

    pub fn pause(&mut self, fade: f32) {
        self.order(Order::Pause { fade });
    }

    pub fn resume(&mut self, fade: f32) {
        self.order(Order::Resume { fade });
    }

    pub fn stop(&mut self) {
        self.order(Order::Stop);
    }

    /// Stop, with another song to follow once it has been fetched. The output
    /// stays open for it, or is opened now: an app that makes no sound is put
    /// to sleep behind a locked screen, and the song would never arrive.
    pub fn wait_for_song(&mut self) {
        self.order(Order::Await);
    }

    pub fn seek(&mut self, to: Duration) {
        self.order(Order::Seek(to));
    }

    /// How many seconds the sound takes to go for another song, and to come
    /// back after a jump within one. 0 is a cut.
    pub fn set_cuts(&mut self, (skip, jump): (f32, f32)) {
        self.order(Order::Cuts(skip, jump));
    }

    pub fn set_effects(&mut self, effects: Effects) {
        self.order(Order::Effects(effects));
    }

    pub fn set_speed(&mut self, speed: f32, keep_pitch: bool) {
        self.order(Order::Speed(speed, keep_pitch));
    }

    pub fn set_key(&mut self, semitones: f32) {
        self.order(Order::Key(semitones));
    }

    /// Whether another key is heard on the output there is. Taken to be so
    /// until there is one.
    pub fn can_change_key(&self) -> bool {
        self.said.lock().map_or(true, |said| said.stretches)
    }

    /// 0.0 to 1.0.
    pub fn set_volume(&mut self, volume: f32) {
        self.order(Order::Volume(volume));
    }

    /// How much of its volume everything that plays has from now on, 0.0 to
    /// 1.0. It glides there, and is there at once while nothing plays. No
    /// order: what the player says of itself counts as before.
    pub fn set_level(&self, level: f32) {
        self.level.store(level.to_bits(), Ordering::Relaxed);
    }

    pub fn set_gains(&mut self, playing: f32, lined_up: Option<f32>) {
        self.order(Order::Gains(playing, lined_up));
    }

    /// The phone has stopped the output, for a call or because headphones were
    /// pulled out. Nothing on the player's side shows it.
    pub fn output_stopped(&mut self) {
        self.order(Order::OutputStopped);
    }

    /// Whether the thread hangs in one of the player's calls. That can happen
    /// when the phone stops the output in the middle of one.
    pub fn is_stuck(&self) -> bool {
        self.given_at.elapsed() > STUCK && self.said().is_none()
    }

    /// What the player says of itself, or nothing while it has yet to carry
    /// out what it was told: until then its word is about a moment ago.
    pub fn said(&self) -> Option<Said> {
        let said = self.said.lock().ok()?.clone();
        (said.done == self.given).then_some(said)
    }

    /// What went wrong since the last time this was asked, in words for the
    /// person holding the phone.
    pub fn troubles(&self) -> Vec<String> {
        self.troubles.lock().map(|mut troubles| std::mem::take(&mut *troubles)).unwrap_or_default()
    }

    /// Whether anyone looks at the samples. They are copied only while so.
    pub fn watch(&self, on: bool) {
        self.watched.store(on, Ordering::Relaxed);
    }

    pub fn samples(&self) -> Samples {
        self.samples.lock().map(|samples| samples.clone()).unwrap_or_default()
    }

    /// Whether anyone looks at what is done to the sound. It is written down
    /// only while so.
    pub fn inspect(&self, on: bool) {
        let was = self.inspected.swap(on, Ordering::Relaxed);
        if on != was && let Ok(mut snapshot) = self.snapshot.lock() {
            // What was seen the last time is of another moment.
            *snapshot = None;
        }
    }

    /// What is known of the sound on its way out. Nothing before the first
    /// song.
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.snapshot.lock().ok()?.clone()
    }
}

/// On Android an output ends when the sound is to go elsewhere, to headphones
/// just put in, say, and another has to be opened there. Not at once: when
/// they are pulled out the system says so too, and then the music is to stop
/// and not to go on aloud. Elsewhere the open output goes along by itself.
const FOLLOW_AFTER: Option<Duration> =
    if cfg!(target_os = "android") { Some(Duration::from_millis(400)) } else { None };

/// What is to be done about an output that may have been lost.
#[derive(Debug, PartialEq)]
enum Follow {
    /// Nothing, or nothing that can be done here.
    No,
    /// The sound is on its way to another output.
    Soon,
    Now,
}

fn follow(after: Option<Duration>, lost: bool, paused: bool, since: &mut Option<Instant>) -> Follow {
    let Some(after) = after.filter(|_| lost && !paused) else {
        *since = None;
        return Follow::No;
    };
    if since.get_or_insert_with(Instant::now).elapsed() < after {
        return Follow::Soon;
    }
    *since = None;
    Follow::Now
}

/// The thread's side of it.
struct Runner {
    player: Option<Player>,
    effects: Effects,
    speed: f32,
    keep_pitch: bool,
    key: f32,
    /// What the output there is can do, see `Said`.
    stretches: bool,
    volume: f32,
    /// See `Deck::set_cuts`.
    cuts: (f32, f32),
    /// How much of the volume the songs have, and how much they are to have.
    /// Not a fade of the player's: each song would begin at full level again.
    level: f32,
    level_to: Arc<AtomicU32>,
    /// When the level last took a step.
    stepped: Instant,
    /// When a fade-out before a pause is over.
    pause_at: Option<Instant>,
    paused: bool,
    /// The phone has stopped the output since it was opened.
    stopped: bool,
    /// Since when a song that should sound has had no output.
    lost_since: Option<Instant>,
    /// Where in the song to go once it sounds again.
    seek_to: Option<Duration>,
    /// A song is on its way, so the output stays open.
    awaits: bool,
    /// Since when nothing has played on an open output.
    rests: Option<Instant>,
    done: u64,
    said: Arc<Mutex<Said>>,
    troubles: Arc<Mutex<Vec<String>>>,
    watched: Arc<AtomicBool>,
    samples: Arc<Mutex<Samples>>,
    inspected: Arc<AtomicBool>,
    snapshot: Arc<Mutex<Option<Snapshot>>>,
}

impl Runner {
    fn run(mut self, orders: Receiver<(u64, Order)>) {
        loop {
            // Often enough for the picture while the sound is watched, for a
            // join without a gap while it plays, and seldom at rest.
            let wait = match (self.paused && self.pause_at.is_none(), self.watched.load(Ordering::Relaxed)) {
                _ if self.level != self.level_wanted() => STEP,
                (true, _) => 250,
                (false, true) => 12,
                (false, false) => 40,
            };
            match orders.recv_timeout(Duration::from_millis(wait)) {
                Ok((number, order)) => {
                    self.carry_out(order);
                    self.done = number;
                    // Whatever else was said meanwhile, before looking again.
                    while let Ok((number, order)) = orders.try_recv() {
                        self.carry_out(order);
                        self.done = number;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.look();
        }
    }

    fn level_wanted(&self) -> f32 {
        f32::from_bits(self.level_to.load(Ordering::Relaxed))
    }

    /// Go on to the level that is wanted. While the sound fades out before a
    /// pause it stays as it is, and in a pause nobody hears it move.
    fn step_level(&mut self) {
        let (wanted, passed) = (self.level_wanted(), self.stepped.elapsed().as_secs_f32());
        self.stepped = Instant::now();
        if self.level == wanted || self.pause_at.is_some() {
            return;
        }
        // A song that goes for one on its way is still heard for a moment.
        let silent = self.paused && !(self.awaits && self.cuts.0 > 0.);
        // The first step after a rest is not for all the time before it.
        self.level = if silent { wanted } else { glided(self.level, wanted, passed.min(0.02)) };
        if let Some(player) = &self.player {
            player.set_volume(self.volume * self.level);
        }
    }

    fn trouble(&self, what: String) {
        log::warn!("{what}");
        if let Ok(mut troubles) = self.troubles.lock() {
            troubles.push(what);
        }
    }

    /// Have an output that sounds. Says so when there is none to be had.
    fn ready(&mut self) -> bool {
        if self.player.is_none() {
            if !self.may_sound() {
                return false;
            }
            match Player::open() {
                Ok(player) => {
                    player.set_effects(&self.effects);
                    player.set_speed(self.speed, self.keep_pitch);
                    player.set_key(self.key);
                    player.set_volume(self.volume * self.level);
                    player.set_cuts(self.cuts.0, self.cuts.1);
                    let snapshot = player.snapshot();
                    self.stretches = snapshot.can_keep_pitch;
                    let output = snapshot.output;
                    log::info!(
                        "output open: {} / {}, {} Hz, {} channels",
                        output.host,
                        output.device,
                        output.rate,
                        output.channels
                    );
                    self.player = Some(player);
                    self.stopped = false;
                }
                Err(err) => {
                    self.trouble(format!("The sound could not be started: {err:#}"));
                    return false;
                }
            }
        }
        // Playing on an output that is stopped would never come back.
        !self.is_cut_off() || self.reopen()
    }

    /// Tell the phone that this app plays now. Android says no during a call,
    /// and leaves it to the app to be quiet then.
    fn may_sound(&self) -> bool {
        let Err(err) = crate::phone::prepare_sound() else { return true };
        if cfg!(target_os = "android") {
            self.trouble(format!("Nothing can play now: {err}."));
            return false;
        }
        log::warn!("the phone was not told that this app plays music: {err}");
        true
    }

    /// Whether playing or seeking would never come back: there is an output,
    /// and it is stopped.
    fn is_cut_off(&self) -> bool {
        self.stopped || self.player.as_ref().is_some_and(Player::output_lost)
    }

    fn reopen(&mut self) -> bool {
        if !self.may_sound() {
            return false;
        }
        let Some(player) = &self.player else { return true };
        match player.reopen_output() {
            Ok(()) => {
                let snapshot = player.snapshot();
                log::info!("the output was opened again: {}", snapshot.output.device);
                self.stretches = snapshot.can_keep_pitch;
                self.stopped = false;
                true
            }
            Err(err) => {
                self.trouble(format!("The sound could not be started again: {err:#}"));
                false
            }
        }
    }

    /// Close the output once nothing has played for a moment. An open one is
    /// fed silence, and to an iPhone that is an app that plays: the lock
    /// screen would go on offering to pause, and the phone would never let
    /// the app sleep. The next play opens it again, see `ready`.
    fn rest(&mut self) {
        let Some(player) = self.player.as_ref().filter(|player| !player.output_lost()) else {
            self.rests = None;
            return;
        };
        if !self.paused || self.pause_at.is_some() || self.awaits {
            self.rests = None;
        } else if self.rests.get_or_insert_with(Instant::now).elapsed() >= REST || self.stopped {
            match player.close_output() {
                Ok(()) => log::info!("nothing plays: the output is closed"),
                Err(err) => log::warn!("closing the output: {err:#}"),
            }
            self.rests = None;
        }
    }

    fn carry_out(&mut self, order: Order) {
        self.rests = None;
        match order {
            Order::Play { audio, gain, blend, at, paused } => {
                self.awaits = false;
                self.pause_at = None;
                self.paused = true;
                self.seek_to = None;
                if !self.ready() {
                    // The song before is still in it, and is not to be taken
                    // for this one.
                    self.player = None;
                    return;
                }
                let Some(player) = &self.player else { return };
                if let Some(at) = at {
                    // It is the one that was on, put on again: where that goes
                    // down first, or this one after its first sound, it stops
                    // for a moment. Or it is somebody else's that is on there
                    // already, and would be late.
                    player.set_cuts(0., 0.);
                    player.play(audio, gain, blend);
                    if let Err(err) = player.seek(at) {
                        log::warn!("starting part-way in: {err:#}");
                    }
                    player.set_cuts(self.cuts.0, self.cuts.1);
                } else {
                    player.play(audio, gain, blend);
                }
                if paused {
                    player.pause();
                }
                self.paused = paused;
            }
            Order::LineUp { audio, gain } => {
                if let Some(player) = &self.player {
                    player.queue(audio, gain);
                }
            }
            Order::Pause { fade } => {
                self.awaits = false;
                let Some(player) = &self.player else { return };
                if fade > 0. && !self.paused && !player.output_lost() {
                    // Dip the level, then pause once it is down.
                    player.fade_to(0., fade);
                    self.pause_at = Some(Instant::now() + Duration::from_secs_f32(fade + 0.02));
                } else {
                    player.pause();
                    self.pause_at = None;
                }
                self.paused = true;
            }
            Order::Resume { fade } => {
                self.pause_at = None;
                if !self.ready() {
                    return;
                }
                let Some(player) = &self.player else { return };
                if let Some(to) = self.seek_to.take()
                    && let Err(err) = player.seek(to)
                {
                    log::warn!("going on from another place: {err:#}");
                }
                player.resume();
                player.fade_to(1., fade.max(0.01));
                self.paused = false;
            }
            Order::Stop => {
                self.awaits = false;
                self.pause_at = None;
                self.paused = true;
                if let Some(player) = &self.player {
                    player.stop();
                }
            }
            Order::Await => {
                self.pause_at = None;
                self.paused = true;
                // On an output that is stopped the song would not go, and be
                // heard going once there is another.
                let cut_off = self.is_cut_off();
                if let Some(player) = &self.player {
                    if cut_off { player.stop() } else { player.stop_softly() }
                }
                self.awaits = self.ready();
            }
            // At rest another app may have the sound, and is to keep it.
            Order::Seek(to) if self.paused && self.is_cut_off() => self.seek_to = Some(to),
            Order::Seek(to) => {
                if !self.ready() {
                    return;
                }
                let Some(player) = &self.player else { return };
                if let Err(err) = player.seek(to) {
                    self.trouble(format!("{err:#}"));
                }
            }
            Order::Cuts(skip, jump) => {
                if let Some(player) = &self.player {
                    player.set_cuts(skip, jump);
                }
                self.cuts = (skip, jump);
            }
            Order::Effects(effects) => {
                if let Some(player) = &self.player {
                    player.set_effects(&effects);
                }
                self.effects = effects;
            }
            Order::Speed(speed, keep_pitch) => {
                if let Some(player) = &self.player {
                    player.set_speed(speed, keep_pitch);
                }
                self.speed = speed;
                self.keep_pitch = keep_pitch;
            }
            Order::Key(semitones) => {
                if let Some(player) = &self.player {
                    player.set_key(semitones);
                }
                self.key = semitones;
            }
            Order::Volume(volume) => {
                if let Some(player) = &self.player {
                    player.set_volume(volume * self.level);
                }
                self.volume = volume;
            }
            Order::Gains(playing, lined_up) => {
                if let Some(player) = &self.player {
                    let (playing, lined_up) = gains_to_set(playing, lined_up, player.loaded());
                    player.set_gains(playing, lined_up);
                }
            }
            Order::OutputStopped => self.stopped = true,
        }
    }

    /// Housekeeping, and writing down how things stand.
    fn look(&mut self) {
        let lost = self.player.as_ref().is_some_and(Player::output_lost);
        let following = match follow(FOLLOW_AFTER, lost, self.paused, &mut self.lost_since) {
            Follow::No => false,
            Follow::Soon => true,
            Follow::Now => self.reopen(),
        };
        let Some(player) = &self.player else {
            self.step_level();
            if let Ok(mut said) = self.said.lock() {
                *said = Said { done: self.done, stretches: self.stretches, ..Said::nothing() };
            }
            return;
        };
        player.poll();
        if self.pause_at.is_some_and(|at| Instant::now() >= at) {
            player.pause();
            self.pause_at = None;
        }
        self.step_level();
        self.rest();
        let Some(player) = &self.player else { return };
        let finished = player.finished();
        let lost = player.output_lost();
        let waiting = player.waiting();
        let now = Said {
            done: self.done,
            open: true,
            lost: (lost || self.stopped) && !following,
            loaded: player.loaded(),
            finished,
            rate: player.song_rate(),
            waiting,
            broken: player.broken_off(),
            stretches: self.stretches,
            position: player.position(),
            read: Instant::now(),
            moving: !self.paused && !finished && !lost && !waiting,
            speed: self.speed,
        };
        if let Ok(mut said) = self.said.lock() {
            *said = now;
        }
        if self.inspected.load(Ordering::Relaxed)
            && let Ok(mut snapshot) = self.snapshot.lock()
        {
            *snapshot = Some(player.snapshot());
        }
        if self.watched.load(Ordering::Relaxed)
            && let Ok(mut samples) = self.samples.lock()
        {
            *samples = player.recent();
        }
    }
}

/// The levelling for the song that sounds and for the one behind it. `loaded`
/// is how many songs the player holds: once one has gone over into the next,
/// and until the app notices, only the later one is left. Both are then its
/// own, since until its first sound the player still counts the one before.
fn gains_to_set(playing: f32, lined_up: Option<f32>, loaded: usize) -> (f32, f32) {
    match lined_up {
        Some(next) if loaded <= 1 => (next, next),
        next => (playing, next.unwrap_or(0.)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_moves_on_between_looks_but_not_for_ever() {
        let mut said = Said { position: Duration::from_secs(10), moving: true, ..Said::nothing() };
        said.read = Instant::now() - Duration::from_secs(60);
        assert_eq!(said.position(), Duration::from_millis(10_250));
        said.moving = false;
        assert_eq!(said.position(), Duration::from_secs(10));
    }

    #[test]
    fn the_sound_is_followed_after_a_moment_unless_it_was_paused_meanwhile() {
        let (after, mut since) = (Some(Duration::from_millis(400)), None);
        assert_eq!(follow(after, false, false, &mut since), Follow::No);
        assert_eq!(follow(after, true, false, &mut since), Follow::Soon);
        since = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(follow(after, true, true, &mut since), Follow::No, "the headphones were pulled out");
        assert_eq!(since, None);
        since = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(follow(after, true, false, &mut since), Follow::Now);
        assert_eq!(follow(after, true, false, &mut since), Follow::Soon, "and the wait begins again");
        assert_eq!(follow(None, true, false, &mut since), Follow::No);
    }

    #[test]
    fn the_level_glides_and_is_there_after_half_a_second() {
        let way = |from: f32, to: f32| {
            let steps = std::iter::successors(Some(from), |at| (*at != to).then(|| glided(*at, to, 0.005)));
            steps.take(1000).collect::<Vec<_>>()
        };
        let up = way(0., 1.);
        assert!(up.is_sorted() && up.windows(2).all(|two| two[1] - two[0] < 0.013), "in small steps");
        assert!((0.3..0.95).contains(&up[60]) && up[100] > 0.95, "{} then {}", up[60], up[100]);
        assert_eq!(up.last(), Some(&1.), "and it arrives");
        let down = way(1., 0.25);
        assert!(down.iter().rev().is_sorted() && down.last() == Some(&0.25));
    }

    #[test]
    fn nothing_is_said_until_an_order_is_carried_out() {
        let mut deck = Deck::start(Effects::default(), 1., true, 0., 1., (0., 0.));
        // Nothing was asked for, so what is known is right.
        assert!(deck.said().is_some_and(|said| said.finished && !said.open));
        deck.stop();
        let by = Instant::now() + Duration::from_secs(5);
        while deck.said().is_none() {
            assert!(Instant::now() < by, "the order was never carried out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

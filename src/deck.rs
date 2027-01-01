//! The engine's player on a thread of its own.
//!
//! Two of the player's calls, playing and seeking, wait for the phone's sound
//! output to read on, and never come back when it has stopped. A call can stop
//! it, and so can headphones being pulled out. Made on the thread that draws,
//! such a call would freeze the app for good. So everything the player is told
//! goes through here in order, and what it says of itself is written down for
//! the rest of the app to read at any time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use symphh_engine::player::{Audio, Effects, Player, Snapshot};

/// How long the sound takes to go before a jump that is faded.
const DIP: f32 = 0.04;

/// How long nothing has to play before the output is closed. Not at once, so
/// that seeking about in a paused song does not open and close it each time.
const REST: Duration = Duration::from_millis(400);

enum Order {
    Play { audio: Audio, gain: f32, blend: f32, at: Option<Duration>, paused: bool },
    LineUp { audio: Audio, gain: f32 },
    /// Have a song ready at this place without a sound of it: others are
    /// waited for. The output stays open meanwhile.
    Ready { audio: Audio, gain: f32, at: Duration },
    /// Be silent at this place. `awaits`: it will not be for long.
    Hold { at: Duration, awaits: bool },
    /// Sound from this place, at this very moment.
    StartAt { from: Duration, when: Instant },
    /// Fades are in seconds, and 0 is none.
    Pause { fade: f32 },
    Resume { fade: f32 },
    Stop,
    /// Silence until a song that is on its way comes.
    Await,
    Seek { to: Duration, fade: f32 },
    Effects(Effects),
    /// The speed, and whether the pitch is kept at it.
    Speed(f32, bool),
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
    /// There is enough of it at its place to go on with, also in a pause.
    pub ready: bool,
    /// All that came of the song has been played, and no more will come.
    pub broken: bool,
    position: Duration,
    /// The same without what the output has only read ahead.
    heard: Duration,
    read: Instant,
    moving: bool,
    speed: f32,
}

impl Said {
    pub(crate) fn nothing() -> Self {
        Self {
            done: 0,
            open: false,
            lost: false,
            loaded: 0,
            finished: true,
            rate: None,
            waiting: false,
            ready: false,
            broken: false,
            position: Duration::ZERO,
            heard: Duration::ZERO,
            read: Instant::now(),
            moving: false,
            speed: 1.,
        }
    }

    /// How far into the song the sound is by now.
    pub fn position(&self) -> Duration {
        self.moved_on(self.position)
    }

    /// The same as exactly as can be told, to compare it with others.
    pub fn heard(&self) -> Duration {
        self.moved_on(self.heard)
    }

    fn moved_on(&self, place: Duration) -> Duration {
        if !self.moving {
            return place;
        }
        // It moves on between two looks. Not for long, though: if the thread
        // has not looked for a while, the sound may be stuck too.
        let since = self.read.elapsed().min(Duration::from_millis(250));
        place + since.mul_f32(self.speed)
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
}

impl Deck {
    /// Start the thread. The phone's output is opened with the first song.
    pub fn start(effects: Effects, speed: f32, keep_pitch: bool, volume: f32) -> Self {
        let (orders, waiting) = channel();
        let said = Arc::new(Mutex::new(Said::nothing()));
        let (troubles, watched, samples) =
            (Arc::<Mutex<Vec<String>>>::default(), Arc::<AtomicBool>::default(), Arc::<Mutex<Samples>>::default());
        let (inspected, snapshot) = (Arc::<AtomicBool>::default(), Arc::<Mutex<Option<Snapshot>>>::default());
        let runner = Runner {
            player: None,
            effects,
            speed,
            keep_pitch,
            volume,
            pause_at: None,
            paused: true,
            stopped: false,
            lost_since: None,
            seek_to: None,
            awaits: false,
            starts: None,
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
        Self { orders, given: 0, given_at: Instant::now(), said, troubles, watched, samples, inspected, snapshot }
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

    /// Have a song wait silently at this place, in place of whatever plays.
    pub fn ready(&mut self, audio: Audio, gain: f32, at: Duration) {
        self.order(Order::Ready { audio, gain, at });
    }

    /// Be silent at this place. `awaits`: it is to go on soon.
    pub fn hold(&mut self, at: Duration, awaits: bool) {
        self.order(Order::Hold { at, awaits });
    }

    /// Have the song sound from this place at this very moment.
    pub fn start_at(&mut self, from: Duration, when: Instant) {
        self.order(Order::StartAt { from, when });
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

    pub fn seek(&mut self, to: Duration, fade: f32) {
        self.order(Order::Seek { to, fade });
    }

    pub fn set_effects(&mut self, effects: Effects) {
        self.order(Order::Effects(effects));
    }

    pub fn set_speed(&mut self, speed: f32, keep_pitch: bool) {
        self.order(Order::Speed(speed, keep_pitch));
    }

    /// 0.0 to 1.0.
    pub fn set_volume(&mut self, volume: f32) {
        self.order(Order::Volume(volume));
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
    volume: f32,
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
    /// When the song was to begin, where that was said.
    starts: Option<Instant>,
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
                // Others wait to hear that the song is here.
                (true, _) if self.awaits => 30,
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
                    player.set_volume(self.volume);
                    let output = player.snapshot().output;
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
                log::info!("the output was opened again: {}", player.snapshot().output.device);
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
                player.play(audio, gain, blend);
                if let Some(at) = at
                    && let Err(err) = player.seek(at)
                {
                    log::warn!("starting part-way in: {err:#}");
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
            Order::Ready { audio, gain, at } => {
                (self.pause_at, self.paused, self.seek_to) = (None, true, None);
                if !self.ready() {
                    self.player = None;
                    return;
                }
                let Some(player) = &self.player else { return };
                player.load(audio, gain);
                if !at.is_zero()
                    && let Err(err) = player.seek(at)
                {
                    log::warn!("getting ready part-way in: {err:#}");
                }
                self.awaits = true;
            }
            Order::Hold { at, awaits } => {
                (self.pause_at, self.paused, self.awaits) = (None, true, awaits);
                let Some(player) = &self.player else { return };
                player.pause();
                if self.is_cut_off() {
                    self.seek_to = Some(at);
                } else if player.position() != at
                    && let Err(err) = player.seek(at)
                {
                    log::warn!("going to another place: {err:#}");
                }
            }
            Order::StartAt { from, when } => {
                (self.pause_at, self.seek_to) = (None, None);
                if !self.ready() {
                    return;
                }
                let Some(player) = &self.player else { return };
                if !self.paused {
                    player.pause();
                }
                if player.position() != from
                    && let Err(err) = player.seek(from)
                {
                    log::warn!("starting from another place: {err:#}");
                }
                player.resume_at(when);
                (self.paused, self.awaits, self.starts) = (false, false, Some(when));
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
            Order::Stop | Order::Await => {
                self.pause_at = None;
                self.paused = true;
                if let Some(player) = &self.player {
                    player.stop();
                }
                self.awaits = matches!(order, Order::Await) && self.ready();
            }
            // At rest another app may have the sound, and is to keep it.
            Order::Seek { to, .. } if self.paused && self.is_cut_off() => self.seek_to = Some(to),
            Order::Seek { to, fade } => {
                if !self.ready() {
                    return;
                }
                let Some(player) = &self.player else { return };
                let fades = fade > 0. && !self.paused;
                if fades {
                    player.fade_to(0., DIP);
                    std::thread::sleep(Duration::from_secs_f32(DIP + 0.02));
                }
                let sought = player.seek(to);
                if fades {
                    player.fade_to(1., fade);
                }
                if let Err(err) = sought {
                    self.trouble(format!("{err:#}"));
                }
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
            Order::Volume(volume) => {
                if let Some(player) = &self.player {
                    player.set_volume(volume);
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
            if let Ok(mut said) = self.said.lock() {
                *said = Said { done: self.done, ..Said::nothing() };
            }
            return;
        };
        player.poll();
        if self.pause_at.is_some_and(|at| Instant::now() >= at) {
            player.pause();
            self.pause_at = None;
        }
        self.rest();
        let Some(player) = &self.player else { return };
        let finished = player.finished();
        let lost = player.output_lost();
        let waiting = player.waiting();
        let read = Instant::now();
        let now = Said {
            done: self.done,
            open: true,
            lost: (lost || self.stopped) && !following,
            loaded: player.loaded(),
            finished,
            rate: player.song_rate(),
            waiting,
            ready: player.is_ready(),
            broken: player.broken_off(),
            position: player.position(),
            heard: player.place_at(read),
            read,
            // Before the moment it is to sound, it stands still.
            moving: !self.paused && !finished && !lost && !waiting && self.starts.is_none_or(|when| read >= when),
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
    fn nothing_is_said_until_an_order_is_carried_out() {
        let mut deck = Deck::start(Effects::default(), 1., true, 1.);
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

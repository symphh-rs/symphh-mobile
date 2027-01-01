//! Listening along: who else on the same server has a song on, and playing
//! what one of them plays. They choose the songs; one's own queue is put
//! aside, and comes back afterwards.
//!
//! The rules are the desktop app's. What a phone adds: nobody is asked about
//! while nobody looks, and the phone may have had the app asleep.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::Context;
use symphh_engine::along::{Along, Here, Sound, Step};
use symphh_engine::config::{SourceConfig, SourceKind};
use symphh_engine::library::{Track, TrackKey};
use symphh_engine::sources::{Listener, Watch};

use super::{Entry, Session};
use crate::order;

/// How often a server is asked who listens: now and then, for the button on
/// Home; while the list is open; and while somebody is listened along with,
/// when all that they do is to be done here as well.
const NOW_AND_THEN: Duration = Duration::from_secs(20);
const WHILE_LOOKED_AT: Duration = Duration::from_secs(3);
const WHILE_ALONG: Duration = Duration::from_secs(1);
/// The same while it is paused here.
const WHILE_PAUSED: Duration = Duration::from_secs(5);
/// A server that cannot say, or that did not answer twice in a row.
const CANNOT_SAY: Duration = Duration::from_secs(5 * 60);
const OUT_OF_REACH: Duration = Duration::from_secs(60);
/// With so long between two looks the phone had the app asleep, and what was
/// known before is old. The server is waited for then, until `Along` takes
/// them for gone.
const ASLEEP: Duration = Duration::from_secs(3);
const NEWS_WITHIN: Duration = Duration::from_secs(16);
/// After so long a sleep in silence it stays silent until Play is pressed: a
/// phone that is taken out of a pocket is not to start by itself.
const FAST_ASLEEP: Duration = Duration::from_secs(60);
/// Somebody this few seconds from one's own place in the same song listens
/// along: a pause or a skip of one's own takes them a moment.
const WITH_ME: f32 = 2.5;
/// A song this close to its end is as good as over.
const NEARLY_OVER: f32 = 3.;
/// Somebody this few seconds into the same song then has it on once more. So
/// long it takes at most to hear of it.
const JUST_BEGUN: f32 = 10.;

#[derive(Default)]
pub(super) struct Company {
    /// Who has a song on, by the source they were seen on.
    people: HashMap<String, Vec<Listener>>,
    asked: HashMap<String, Asking>,
    /// The list of them is open.
    looked_at: bool,
    /// The app is not on the screen.
    away: bool,
    following: Option<Following>,
}

/// What came of asking a server.
struct Asking {
    /// As it was then: a source whose address was changed is another server.
    kind: SourceKind,
    when: Instant,
    /// The answer is yet to come.
    busy: bool,
    watch: Option<Arc<Watch>>,
    cannot_say: bool,
    /// How many times in a row there was no answer.
    failed: u32,
    /// Somebody on it has just been joined: ask again as soon as may be.
    at_once: bool,
}

/// Somebody who is listened along with, and what was on here before.
struct Following {
    along: Along,
    kept: Kept,
    /// When they were last minded, which is ten times a second.
    minded: Instant,
    /// Nothing is done before there is news of them, or until then.
    waits: Option<Instant>,
}

/// One's own queue while somebody else chooses the songs.
pub(super) struct Kept {
    pub(super) queue: Vec<Entry>,
    pub(super) at: usize,
    /// How many songs right behind that one were asked for with Play next.
    pub(super) asked: usize,
    pub(super) elapsed: f32,
    /// What `Session::queue_rev` was when it was last changed.
    pub(super) rev: u64,
}

impl Kept {
    /// Put songs in it: right after the one that was on, or at the end. The
    /// former come before any that chance picks, here as well.
    pub(super) fn add(&mut self, added: Vec<Track>, next: bool) {
        let mut place = self.queue.len();
        // In an empty one there is no song for them to come after.
        if next && place > 0 {
            let put = order::put_next(self.at, self.asked, None, added.len());
            (place, self.asked) = (put.place.min(place), put.asked);
        }
        self.queue.splice(place..place, added.into_iter().map(Entry::from));
    }
}

impl Following {
    fn with(theirs: Listener, kept: Kept, now: Instant) -> Self {
        Self { along: Along::with(theirs, now), kept, minded: now, waits: None }
    }

    /// Look at them anew. True when the phone had the app asleep until now:
    /// that they were not heard of meanwhile says nothing, so they get their
    /// time once more, and nothing is done by what is known from before.
    /// `silent`: nothing sounds here.
    fn wakes(&mut self, silent: bool, now: Instant) -> bool {
        let slept = now.saturating_duration_since(std::mem::replace(&mut self.minded, now));
        if slept < ASLEEP {
            return false;
        }
        let paused = self.along.paused_here() || (silent && slept >= FAST_ASLEEP);
        self.along = Along::with(self.along.theirs().clone(), now);
        self.along.pause_here(paused);
        self.waits = Some(now + NEWS_WITHIN);
        true
    }

    fn hear(&mut self, listeners: &[Listener]) {
        self.along.hear(listeners);
        self.waits = None;
    }

    /// Whether there has to be news before anything is done.
    fn is_waiting(&self, now: Instant) -> bool {
        self.waits.is_some_and(|until| now < until)
    }
}

impl Company {
    /// Whether somebody else chooses the songs.
    pub(super) fn leads(&self) -> bool {
        self.following.is_some()
    }

    /// Whether what they play is to sound here too, now or when they go on.
    pub(super) fn goes_along(&self) -> bool {
        self.following.as_ref().is_some_and(|following| !following.along.paused_here())
    }

    /// How far into their song they are at this moment, in seconds.
    pub(super) fn place(&self) -> Option<f32> {
        self.following.as_ref().map(|following| following.along.place(Instant::now()).as_secs_f32())
    }

    pub(super) fn kept(&self) -> Option<&Kept> {
        self.following.as_ref().map(|following| &following.kept)
    }

    pub(super) fn kept_mut(&mut self) -> Option<&mut Kept> {
        self.following.as_mut().map(|following| &mut following.kept)
    }

    /// Whether this source is to be asked again.
    fn is_due(&self, source: &SourceConfig, now: Instant) -> bool {
        let along = self.following.as_ref().filter(|f| f.along.theirs().source_id == source.id);
        if self.away && along.is_none() {
            return false;
        }
        let Some(asked) = self.asked.get(&source.id).filter(|asked| asked.kind == source.kind) else { return true };
        let every = match along {
            _ if asked.at_once => Duration::ZERO,
            _ if asked.cannot_say => CANNOT_SAY,
            Some(following) if following.along.paused_here() => WHILE_PAUSED,
            Some(_) => WHILE_ALONG,
            None if asked.failed > 1 => OUT_OF_REACH,
            None if self.looked_at => WHILE_LOOKED_AT,
            None => NOW_AND_THEN,
        };
        !asked.busy && now.saturating_duration_since(asked.when) >= every
    }

    /// The app is on the screen again.
    fn looked_at_again(&mut self) {
        self.away = false;
        for asked in self.asked.values_mut().filter(|asked| !asked.cannot_say) {
            asked.at_once = true;
        }
    }

    fn ask_at_once(&mut self, source: &str) {
        if let Some(asked) = self.asked.get_mut(source) {
            asked.at_once = true;
        }
    }
}

fn same_person(one: &Listener, other: &Listener) -> bool {
    one.source_id == other.source_id && one.user == other.user
}

/// One entry for each person, by name. Somebody with a song on in two places
/// is shown with the one that plays.
fn one_each<'a>(listeners: impl Iterator<Item = &'a Listener>) -> Vec<&'a Listener> {
    let mut all: Vec<&Listener> = listeners.collect();
    all.sort_by_key(|l| (l.user.to_lowercase(), l.user.as_str(), l.source_id.as_str(), l.paused));
    all.dedup_by(|next, kept| same_person(next, kept));
    all
}

/// What the screens show of somebody.
fn shown(listener: &Listener) -> (&str, TrackKey, bool) {
    (&listener.user, listener.track.key(), listener.paused)
}

/// What the player here is doing, as `Along` wants to know it.
fn sound(loading: bool, on_deck: bool, playing: bool, waiting: bool) -> Sound {
    match (loading, on_deck, playing) {
        (true, ..) => Sound::Coming,
        (_, false, _) => Sound::Nothing,
        (_, _, false) => Sound::Paused,
        _ if waiting => Sound::Coming,
        _ => Sound::Playing,
    }
}

/// Whether a song that they go on from is as good as over here too.
fn nearly_over(at: f32, length: f32) -> bool {
    length > 0. && at + NEARLY_OVER >= length
}

/// Whether they have gone on from a song: to another, or to the same one again
/// where they have it on repeat.
fn is_their_next(step: &Step) -> bool {
    match step {
        Step::Start => true,
        Step::Seek(to) => to.as_secs_f32() < JUST_BEGUN,
        _ => false,
    }
}

/// A name cut to so many letters, for where there is little room.
pub fn shortened(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        return name.to_string();
    }
    let kept: String = name.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

impl Session {
    // ---- Who listens ---------------------------------------------------

    /// Everybody else with a song on, and whoever is listened along with.
    pub fn people(&self) -> Vec<&Listener> {
        let seen = self.company.people.iter().filter(|(source, _)| self.is_on(source)).flat_map(|(_, all)| all);
        let mut people = one_each(seen);
        // Between two songs the server does not list them.
        if let Some(theirs) = self.following()
            && !people.iter().any(|listener| same_person(listener, theirs))
        {
            people.push(theirs);
        }
        people
    }

    /// Who is listened along with.
    pub fn following(&self) -> Option<&Listener> {
        self.company.following.as_ref().map(|following| following.along.theirs())
    }

    pub fn is_following(&self, listener: &Listener) -> bool {
        self.following().is_some_and(|theirs| same_person(theirs, listener))
    }

    /// The list of them is opened or closed.
    pub fn look_at_people(&mut self, on: bool) {
        self.company.looked_at = on;
    }

    /// They have paused the song, and so it is silent here too: Play does
    /// nothing until they go on.
    pub fn they_paused(&self) -> bool {
        self.company.goes_along() && self.following().is_some_and(|theirs| theirs.paused)
    }

    /// Nobody looks at the app any more.
    pub fn went_away(&mut self) {
        self.company.away = true;
    }

    pub(super) fn looked_at_again(&mut self) {
        self.company.looked_at_again();
    }

    /// Ask the servers whose turn it is who listens to what.
    pub(super) fn ask_who_listens(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let due: Vec<SourceConfig> = self
            .sources_on()
            .filter(|source| matches!(source.kind, SourceKind::Subsonic { .. }) && self.company.is_due(source, now))
            .cloned()
            .collect();
        for source in due {
            let before = self.company.asked.remove(&source.id).filter(|asked| asked.kind == source.kind);
            let (watch, failed) = before.map_or((None, 0), |before| (before.watch, before.failed));
            let asked = Asking {
                kind: source.kind.clone(),
                when: now,
                busy: true,
                watch: None,
                cannot_say: false,
                failed,
                at_once: false,
            };
            self.company.asked.insert(source.id.clone(), asked);
            let id = source.id.clone();
            let asking = cx.background_executor().spawn(async move {
                let watch = match watch {
                    Some(watch) => watch,
                    None => match Watch::on(&source)? {
                        Some(watch) => Arc::new(watch),
                        None => return Ok(None),
                    },
                };
                let listeners = watch.listeners()?;
                anyhow::Ok(Some((watch, listeners)))
            });
            cx.spawn(async move |this, cx| {
                let answer = asking.await;
                this.update(cx, |this, cx| this.told_who_listens(&id, now, answer, cx)).ok();
            })
            .detach();
        }
    }

    fn told_who_listens(
        &mut self,
        source: &str,
        when: Instant,
        answer: anyhow::Result<Option<(Arc<Watch>, Vec<Listener>)>>,
        cx: &mut Context<Self>,
    ) {
        // The source was changed while it was asked.
        let Some(asked) = self.company.asked.get_mut(source).filter(|asked| asked.when == when) else { return };
        asked.busy = false;
        let listeners = match answer {
            Ok(Some((watch, listeners))) => {
                asked.watch = Some(watch);
                asked.failed = 0;
                listeners
            }
            Ok(None) => {
                asked.cannot_say = true;
                Vec::new()
            }
            Err(err) => {
                asked.failed += 1;
                if asked.failed == 1 {
                    log::warn!("asking a server who listens: {err:#}");
                    return;
                }
                Vec::new()
            }
        };
        let answered = asked.failed == 0;
        let before = self.company.people.remove(source).unwrap_or_default();
        let listeners: Vec<Listener> =
            listeners.into_iter().map(|listener| self.with_known_song(listener, &before)).collect();
        if !before.iter().map(shown).eq(listeners.iter().map(shown)) {
            cx.notify();
        }
        let speed = self.speed();
        if let Some(following) = self.company.following.as_mut().filter(|_| answered) {
            following.hear(&listeners);
        }
        self.company.people.insert(source.to_string(), listeners);
        if self.speed() != speed {
            self.apply_speed();
            cx.notify();
        }
        self.keep_along(cx);
    }

    /// Their song as the library here has it, with its cover. `before` is who
    /// was listening when the server was last asked: most still hear the same.
    fn with_known_song(&self, mut listener: Listener, before: &[Listener]) -> Listener {
        let key = listener.track.key();
        if let Some(before) = before.iter().find(|before| before.track.cover.is_some() && before.track.key() == key) {
            listener.track = before.track.clone();
            return listener;
        }
        let in_library = self.library.by_key.get(&key).copied();
        let known = in_library.map(|place| &self.library.tracks[place]).filter(|track| track.key() == key);
        let known = known.or_else(|| self.synced.get(&listener.source_id)?.iter().find(|track| track.key() == key));
        if let Some(known) = known {
            listener.track = known.clone();
        }
        let track = &mut listener.track;
        if let Some(cover) = in_library.and_then(|place| self.library.cover_of(place)) {
            track.cover = Some(cover.clone());
        } else if track.cover.is_none() {
            let album = self.library.albums.iter().find(|a| a.title == track.album && a.artist == track.album_artist);
            track.cover = album.and_then(|album| album.cover.clone());
        }
        listener
    }

    /// Whether somebody hears what is heard here, at the same place: they
    /// listen along, with the user or with the same person. To follow them in
    /// turn would leave nobody to choose the songs.
    pub fn is_with_me(&self, listener: &Listener) -> bool {
        let same_song = self.current().is_some_and(|track| track.key() == listener.track.key());
        let place = listener.place(Instant::now()).as_secs_f32();
        self.listening.is_some() && same_song && (place - self.position()).abs() < WITH_ME
    }

    // ---- Playing along -------------------------------------------------

    /// One's own queue and the place in it, also while somebody else chooses
    /// the songs.
    pub fn own_queue(&self) -> (&[Entry], usize) {
        self.company.kept().map_or((&self.queue, self.at), |kept| (&kept.queue, kept.at))
    }

    /// The speed songs play at: theirs, while somebody is listened along with.
    pub(super) fn speed(&self) -> f32 {
        self.following().map_or(self.settings.playback.speed, |theirs| theirs.speed)
    }

    fn apply_speed(&mut self) {
        let speed = self.speed();
        self.deck.set_speed(speed, self.settings.playback.keep_pitch);
    }

    /// Play what they play from now on, from the place they have reached.
    pub fn listen_along(&mut self, listener: Listener, cx: &mut Context<Self>) {
        if self.is_with_me(&listener) {
            return;
        }
        self.forget_stops();
        self.stir();
        // That one's own queue is back is no news any more.
        self.news = None;
        let kept = match self.company.following.take() {
            // From one person to another: the queue kept is still one's own.
            Some(before) => before.kept,
            None => Kept {
                elapsed: self.position(),
                at: self.at,
                asked: std::mem::take(&mut self.asked),
                queue: std::mem::take(&mut self.queue),
                rev: self.queue_rev,
            },
        };
        // What was heard of them may be some seconds old.
        self.company.ask_at_once(&listener.source_id);
        self.company.following = Some(Following::with(listener, kept, Instant::now()));
        self.apply_speed();
        self.show_theirs(cx);
        // Nobody is passing songs by: this one is fetched right away.
        self.put_on_at = None;
        self.keep_along(cx);
    }

    /// Nobody else chooses the songs any more: what was kept is handed back.
    pub(super) fn end_along(&mut self) -> Option<Kept> {
        let following = self.company.following.take()?;
        self.apply_speed();
        Some(following.kept)
    }

    /// Stop listening along. One's own queue is back, paused where it was.
    pub fn leave_along(&mut self, cx: &mut Context<Self>) {
        if !self.company.leads() {
            return;
        }
        self.stop();
        let Some(kept) = self.end_along() else { return };
        self.queue = kept.queue;
        (self.at, self.asked) = (kept.at, kept.asked);
        self.queue_rev += 1;
        self.begin_song(cx);
        self.elapsed = kept.elapsed;
        self.resume_at = Some(kept.elapsed).filter(|at| *at > 0.);
        // Sources may have been switched off meanwhile.
        self.drop_hidden_songs(cx);
        self.publish();
        cx.notify();
    }

    /// Their song is the whole queue.
    fn put_theirs(&mut self) {
        let Some(theirs) = self.following().map(|theirs| theirs.track.clone()) else { return };
        self.queue = vec![theirs.into()];
        self.at = 0;
        self.queue_rev += 1;
        self.resume_at = None;
    }

    /// Show their song without playing it.
    fn show_theirs(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.put_theirs();
        self.begin_song(cx);
        self.elapsed = self.company.place().unwrap_or_default();
        self.publish();
        cx.notify();
    }

    /// Do here what they have done. Called ten times a second, and whenever
    /// something was heard of them.
    pub(super) fn keep_along(&mut self, cx: &mut Context<Self>) {
        let (now, silent) = (Instant::now(), !self.is_going());
        let Some(following) = &mut self.company.following else { return };
        if following.wakes(silent, now) {
            let source = following.along.theirs().source_id.clone();
            self.company.ask_at_once(&source);
            return;
        }
        if following.is_waiting(now) {
            return;
        }
        let said = self.deck.said();
        let finished = said.as_ref().is_some_and(|said| said.finished);
        if finished && self.playing && !self.loading {
            // That is seen to first, in `follow_sound`.
            return;
        }
        // It has yet to do what it was told, or has no output to play on.
        let waiting = said.is_none_or(|said| said.waiting || said.lost || !said.open);
        let here = Here {
            song: self.current().map(Track::key),
            at: Duration::from_secs_f32(self.position()),
            sound: sound(self.loading, self.on_deck && !finished, self.playing, waiting),
        };
        let over = self.playing && nearly_over(self.position(), self.length());
        let fade = self.pause_fade();
        let Some(following) = &mut self.company.following else { return };
        let step = following.along.step(&here, now);
        // They were a moment ahead, and this may have been the last song that
        // was to be heard here.
        if over && is_their_next(&step) && self.sleep.count_song() {
            self.song_over_along(true, cx);
            return;
        }
        match step {
            Step::Keep => {}
            Step::Show => self.show_theirs(cx),
            Step::Start => {
                self.put_theirs();
                self.start_theirs(cx);
            }
            Step::Seek(to) => self.move_to(to, cx),
            // Not here yet: it is put on when they go on.
            Step::Pause if self.loading => self.show_theirs(cx),
            Step::Pause => self.sound_goes(false, fade, cx),
            Step::GoOn(from) => {
                self.move_to(from, cx);
                self.sound_goes(true, fade, cx);
            }
            Step::Leave => self.they_left(cx),
        }
    }

    fn they_left(&mut self, cx: &mut Context<Self>) {
        let Some(Listener { user, source_id, .. }) = self.following().cloned() else { return };
        let no_answer = |asked: &Asking| asked.failed > 0 || (asked.busy && asked.when.elapsed() > WHILE_PAUSED);
        let lost = self.company.asked.get(&source_id).is_some_and(no_answer);
        self.leave_along(cx);
        let why = if lost { "The server cannot be reached".into() } else { format!("{user} has stopped listening") };
        let back = if self.queue.is_empty() { "" } else { " Your own queue is back." };
        self.say_after(format!("{why}.{back}"), cx);
    }

    /// Play or Pause while somebody else chooses the songs. A pause is one's
    /// own and lasts whatever they do, also where nothing sounds just now
    /// because they have paused. Going on lands where they are by then.
    pub(super) fn set_along(&mut self, on: bool, fade: f32, cx: &mut Context<Self>) {
        let Some(following) = &mut self.company.following else { return };
        following.along.pause_here(!on);
        if !on && self.playing && !self.loading {
            self.sound_goes(false, fade, cx);
        }
        // One that is on its way is called off.
        self.keep_along(cx);
        cx.notify();
    }

    /// Stay silent until Play is pressed: the sound was taken away.
    pub(super) fn rest_along(&mut self) {
        if let Some(following) = &mut self.company.following {
            following.along.pause_here(true);
        }
    }

    /// Their song ran out. What comes next is theirs to say, unless this was
    /// the `last` that was to be heard here.
    pub(super) fn song_over_along(&mut self, last: bool, cx: &mut Context<Self>) {
        let length = self.length();
        self.stop();
        self.elapsed = length;
        if last {
            self.rest_along();
        } else {
            // Or the phone could put the app to sleep before the next.
            self.deck.wait_for_song();
        }
        self.publish();
        cx.notify();
    }
}

#[cfg(test)]
pub(super) mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{
        Asking, Company, Context, Duration, Entry, Following, Here, Instant, Kept, Listener, Session, Sound, SourceConfig, SourceKind,
        Step, Track, is_their_next, nearly_over, one_each, shortened, sound,
    };
    use symphh_engine::library::Library;

    use crate::look::skip::To;
    use crate::session::Sleep;
    use crate::session::tests::with_session;

    fn song(id: &str) -> Track {
        serde_json::from_value(serde_json::json!({
            "source_id": "home", "locator": {"Subsonic": id},
            "title": id, "artist": "Art", "album": "Alb", "album_artist": "Art",
            "disc": 1, "number": 1, "secs": 200, "added": 0, "cover": null, "cover_id": null,
        }))
        .unwrap()
    }

    fn on(source: &str, user: &str, player: &str, paused: bool) -> Listener {
        Listener {
            source_id: source.into(),
            user: user.into(),
            player: player.into(),
            track: song("s1"),
            paused,
            at: Duration::ZERO,
            speed: 1.,
            seen: Instant::now(),
            unsure: Duration::ZERO,
        }
    }

    fn kept(songs: &[&str], at: usize) -> Kept {
        Kept { queue: songs.iter().map(|id| song(id).into()).collect(), at, asked: 0, elapsed: 0., rev: 0 }
    }

    fn names(kept: &Kept) -> Vec<&str> {
        kept.queue.iter().map(|track| track.title.as_str()).collect()
    }

    pub fn sam_paused() -> Listener {
        on("home", "sam", "web", true)
    }

    pub fn server(id: &str) -> SourceConfig {
        SourceConfig {
            id: id.into(),
            kind: SourceKind::Subsonic { url: "http://music.test".into(), username: "me".into() },
            enabled: true,
            hidden_libraries: Vec::new(),
        }
    }

    fn asked(source: &SourceConfig, when: Instant) -> Asking {
        Asking { kind: source.kind.clone(), when, busy: false, watch: None, cannot_say: false, failed: 0, at_once: false }
    }

    fn secs(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn everybody_is_listed_once_by_name() {
        let all = [
            on("home", "sam", "phone", true),
            on("home", "Alex", "web", false),
            on("home", "sam", "desktop", false),
            on("work", "sam", "web", true),
        ];
        let listed: Vec<_> = one_each(all.iter()).iter().map(|l| (l.user.as_str(), l.player.as_str())).collect();
        // The same name on another server is somebody else.
        assert_eq!(listed, [("Alex", "web"), ("sam", "desktop"), ("sam", "web")]);
    }

    #[test]
    fn a_server_is_asked_as_often_as_it_matters() {
        let now = Instant::now();
        let home = server("home");
        let mut company = Company::default();
        assert!(company.is_due(&home, now), "never asked");
        company.asked.insert("home".into(), asked(&home, now));
        let every = |company: &Company| (1..1000).find(|after| company.is_due(&home, now + secs(*after)));
        assert_eq!(every(&company), Some(20));
        company.looked_at = true;
        assert_eq!(every(&company), Some(3));
        company.following = Some(Following::with(on("home", "sam", "web", false), kept(&[], 0), now));
        assert_eq!(every(&company), Some(1));
        company.following.as_mut().unwrap().along.pause_here(true);
        assert_eq!(every(&company), Some(5));
        // Somebody on another server says nothing about this one.
        company.following = Some(Following::with(on("work", "sam", "web", false), kept(&[], 0), now));
        company.looked_at = false;
        assert_eq!(every(&company), Some(20));
        company.asked.get_mut("home").unwrap().failed = 2;
        assert_eq!(every(&company), Some(60));
        company.asked.get_mut("home").unwrap().cannot_say = true;
        assert_eq!(every(&company), Some(300));
        company.asked.get_mut("home").unwrap().busy = true;
        assert_eq!(every(&company), None, "the answer is yet to come");
        // Somebody on it was joined while it was being asked: it is asked
        // again, but not before that answer is here.
        company.asked.get_mut("home").unwrap().at_once = true;
        assert!(!company.is_due(&home, now));
        company.asked.get_mut("home").unwrap().busy = false;
        assert!(company.is_due(&home, now));
    }

    #[test]
    fn a_server_at_another_address_is_another_server() {
        let now = Instant::now();
        let home = server("home");
        let mut company = Company::default();
        company.asked.insert("home".into(), asked(&home, now));
        let kind = SourceKind::Subsonic { url: "http://other.test".into(), username: "me".into() };
        assert!(company.is_due(&SourceConfig { kind, ..home.clone() }, now));
        assert!(!company.is_due(&home, now));
    }

    #[test]
    fn nobody_is_asked_about_while_nobody_looks() {
        let now = Instant::now();
        let home = server("home");
        let mut company = Company { away: true, ..Default::default() };
        assert!(!company.is_due(&home, now));
        company.asked.insert("home".into(), asked(&home, now));
        assert!(!company.is_due(&home, now + secs(900)));
        // Whoever is listened along with is followed behind a locked screen.
        company.following = Some(Following::with(on("home", "sam", "web", false), kept(&[], 0), now));
        assert!(company.is_due(&home, now + secs(1)));
        assert!(!company.is_due(&server("work"), now + secs(900)), "a server they are not on");
    }

    #[test]
    fn whoever_opens_the_app_again_does_not_wait_for_it() {
        let now = Instant::now();
        let (home, work) = (server("home"), server("work"));
        let mut company = Company { away: true, ..Default::default() };
        company.asked.insert("home".into(), Asking { failed: 2, ..asked(&home, now) });
        company.asked.insert("work".into(), Asking { cannot_say: true, ..asked(&work, now) });
        company.looked_at_again();
        assert!(company.is_due(&home, now + secs(1)), "it may be in reach now");
        assert!(!company.is_due(&work, now + secs(1)), "it will not have learnt it meanwhile");
    }

    #[test]
    fn songs_added_meanwhile_are_for_afterwards() {
        let mut own = kept(&["a", "b"], 0);
        own.add(vec![song("next")], true);
        own.add(vec![song("last")], false);
        assert_eq!(names(&own), ["a", "next", "b", "last"]);
        let mut none = kept(&[], 0);
        none.add(vec![song("first"), song("second")], true);
        assert_eq!(names(&none), ["first", "second"]);
    }

    #[test]
    fn songs_asked_for_meanwhile_come_before_chance_picks() {
        let mut own = Kept { asked: 1, ..kept(&["on", "asked", "b"], 0) };
        own.add(vec![song("x"), song("y")], true);
        own.add(vec![song("last")], false);
        assert_eq!((names(&own), own.asked), (vec!["on", "x", "y", "asked", "b", "last"], 3));
        let mut none = kept(&[], 0);
        none.add(vec![song("first"), song("second")], true);
        assert_eq!(none.asked, 0, "the first is the one that is on");
        none.add(vec![song("next")], true);
        assert_eq!((names(&none), none.asked), (vec!["first", "next", "second"], 1));
    }

    /// What the player does before anything was put on.
    fn nothing_on() -> Here {
        Here { song: None, at: Duration::ZERO, sound: Sound::Nothing }
    }

    #[test]
    fn a_sleeping_app_does_not_take_them_for_gone() {
        let start = Instant::now();
        let mut following = Following::with(on("home", "sam", "web", false), kept(&[], 0), start);
        assert!(!following.wakes(true, start + Duration::from_millis(100)));
        assert!(!following.is_waiting(start + Duration::from_millis(100)));
        // The phone slept for half a minute. Nothing is done before there is news.
        let woke = start + secs(30);
        assert!(following.wakes(true, woke));
        assert!(following.is_waiting(woke));
        assert!(!following.wakes(true, woke + Duration::from_millis(100)));
        following.hear(&[on("home", "sam", "web", false)]);
        assert!(!following.is_waiting(woke + secs(1)));
        assert_eq!(following.along.step(&nothing_on(), woke + secs(1)), Step::Start);
    }

    #[test]
    fn a_phone_taken_up_after_a_long_time_stays_silent() {
        let start = Instant::now();
        let woken = |after: u64, silent: bool| {
            let mut following = Following::with(on("home", "sam", "web", false), kept(&[], 0), start);
            following.wakes(silent, start + secs(after));
            following.along.paused_here()
        };
        assert!(!woken(30, true));
        assert!(woken(600, true));
        assert!(!woken(600, false), "what sounds goes on");
    }

    #[test]
    fn a_pause_of_ones_own_outlasts_a_sleep() {
        let start = Instant::now();
        let mut following = Following::with(on("home", "sam", "web", false), kept(&[], 0), start);
        following.along.pause_here(true);
        assert!(following.wakes(true, start + secs(30)));
        assert!(following.along.paused_here());
    }

    #[test]
    fn without_news_after_a_sleep_they_have_stopped() {
        let start = Instant::now();
        let mut following = Following::with(on("home", "sam", "web", false), kept(&[], 0), start);
        let woke = start + secs(30);
        assert!(following.wakes(true, woke));
        assert!(following.is_waiting(woke + secs(14)));
        assert!(!following.is_waiting(woke + secs(17)));
        assert_eq!(following.along.step(&nothing_on(), woke + secs(17)), Step::Leave);
    }

    #[test]
    fn what_sounds_here_is_told_apart() {
        assert_eq!(sound(true, false, false, false), Sound::Coming, "on its way");
        assert_eq!(sound(false, false, false, false), Sound::Nothing);
        assert_eq!(sound(false, true, false, false), Sound::Paused);
        assert_eq!(sound(false, true, true, true), Sound::Coming, "more of it has to come");
        assert_eq!(sound(false, true, true, false), Sound::Playing);
    }

    #[test]
    fn the_sleep_timer_counts_songs_that_they_choose() {
        let mut sleep = Sleep::AfterSongs(2);
        // They went on a moment before the end, and in the middle of the next.
        let went_on = |sleep: &mut Sleep, at: f32| nearly_over(at, 200.) && sleep.count_song();
        assert!(!went_on(&mut sleep, 198.));
        assert_eq!(sleep, Sleep::AfterSongs(1));
        assert!(!went_on(&mut sleep, 90.));
        assert_eq!(sleep, Sleep::AfterSongs(1), "one that is skipped is not heard to its end");
        assert!(went_on(&mut sleep, 199.));
        assert_eq!(sleep, Sleep::Never);
        assert!(!nearly_over(500., 0.), "nobody knows how long it is");
    }

    #[test]
    fn the_sleep_timer_counts_a_song_they_have_on_repeat() {
        let start = Instant::now();
        let sam = |at: f32, seen: Instant| Listener { at: Duration::from_secs_f32(at), seen, ..on("home", "sam", "web", false) };
        let mut following = Following::with(sam(195., start), kept(&[], 0), start);
        let here = |at: f32| Here { song: Some(song("s1").key()), at: Duration::from_secs_f32(at), sound: Sound::Playing };
        assert!(!is_their_next(&following.along.step(&here(195.), start)));
        // It begins again there while its last seconds are on here.
        following.hear(&[sam(0.6, start + secs(4))]);
        let step = following.along.step(&here(199.), start + secs(4));
        assert_eq!(step, Step::Seek(Duration::from_secs_f32(0.6)));
        assert!(is_their_next(&step));
        assert!(!is_their_next(&Step::Seek(secs(120))), "they only went to another place in it");
        assert!(!is_their_next(&Step::Pause));
    }

    /// One's own queue of four, the second of them on, with one behind it
    /// that was asked for. Then along with Sam, who has paused: a test makes
    /// no sound.
    pub fn along_with_sam(session: &mut Session, cx: &mut Context<Session>) {
        session.sources.push(server("home"));
        session.queue = ["a", "b", "c", "d"].map(|id| song(id).into()).to_vec();
        (session.at, session.asked, session.elapsed, session.shuffle) = (1, 1, 42., true);
        session.queue_rev += 1;
        session.listen_along(on("home", "sam", "web", true), cx);
        assert!(session.company.leads() && session.they_paused());
    }

    fn titles(queue: &[Entry]) -> Vec<&str> {
        queue.iter().map(|track| track.title.as_str()).collect()
    }

    #[test]
    fn what_was_asked_for_next_is_still_next_afterwards() {
        with_session("along-asked", |session, cx| {
            along_with_sam(session, cx);
            assert_eq!((titles(&session.queue), session.asked), (vec!["s1"], 0));
            // It is what a restart brings back.
            let mark = session.bookmark().expect("there is a queue");
            assert_eq!((mark.track, mark.at, mark.asked, mark.elapsed), (song("b").key(), 1, 1, 40));

            session.library = Library::build(vec![song("x"), song("y")]);
            let [x, y] = ["x", "y"].map(|id| session.library.by_key[&song(id).key()]);
            session.enqueue(vec![x], true, cx);
            session.enqueue(vec![y], false, cx);
            assert_eq!((titles(&session.queue), session.asked), (vec!["s1"], 0), "theirs is as it was");
            assert_eq!(session.bookmark().map(|mark| mark.asked), Some(2));

            session.leave_along(cx);
            assert!(!session.company.leads());
            assert_eq!(titles(&session.queue), ["a", "b", "x", "c", "d", "y"]);
            assert_eq!((session.at, session.asked, session.position()), (1, 2, 42.));
        });
    }

    #[test]
    fn the_queue_menu_does_nothing_while_they_choose() {
        with_session("along-menu", |session, cx| {
            along_with_sam(session, cx);
            // As if there were more than their song: a menu that was open before.
            session.queue.extend([song("t"), song("u")].map(Entry::from));
            let rev = session.queue_rev;
            session.play_queued_next(2, cx);
            session.move_queued(1, 2, cx);
            session.remove_queued(1, cx);
            session.play_queued(2, cx);
            session.toggle_shuffle(cx);
            session.skip(To::Next, cx);
            session.jump(30., cx);
            assert_eq!(titles(&session.queue), ["s1", "t", "u"]);
            assert_eq!((session.at, session.asked, session.queue_rev, session.shuffle), (0, 0, rev, true));
            assert!(session.company.leads() && session.notice.is_none(), "and nothing is said of it");
        });
    }

    #[test]
    fn a_deleted_playlist_can_be_brought_back_when_they_leave() {
        with_session("along-undo", |session, cx| {
            let said = |session: &Session| session.notice.as_ref().map(|notice| notice.text.to_string());
            for undoes in [true, false] {
                along_with_sam(session, cx);
                session.new_playlist("Mix", &[], cx);
                let id = session.collections.playlists[0].id.clone();
                session.delete_playlist(&id, cx);
                session.they_left(cx);
                assert!(!session.company.leads());
                assert_eq!(said(session).as_deref(), Some("“Mix” was deleted"));
                if undoes { session.undo(cx) } else { session.dismiss_notice(cx) }
                assert_eq!(session.collections.playlists.len(), usize::from(undoes));
                session.collections.playlists.clear();
                assert_eq!(said(session).as_deref(), Some("sam has stopped listening. Your own queue is back."));
                session.dismiss_notice(cx);
                assert_eq!(said(session), None, "each is said once");
            }
            along_with_sam(session, cx);
            session.they_left(cx);
            assert!(said(session).is_some(), "with nothing to wait for it is said at once");
        });
    }

    #[test]
    fn old_news_is_not_said_once_somebody_is_joined_again() {
        with_session("along-old-news", |session, cx| {
            along_with_sam(session, cx);
            session.new_playlist("Mix", &[], cx);
            let id = session.collections.playlists[0].id.clone();
            session.delete_playlist(&id, cx);
            session.they_left(cx);
            session.listen_along(on("home", "alex", "web", true), cx);
            assert!(session.notice.as_ref().is_some_and(|notice| notice.undo.is_some()), "it can still be brought back");
            session.dismiss_notice(cx);
            assert!(session.notice.is_none(), "one's own queue is not back");
        });
    }

    #[test]
    fn a_long_name_is_cut() {
        assert_eq!(shortened("sam", 11), "sam");
        assert_eq!(shortened("maximilianus", 11), "maximilian…");
        assert_eq!(shortened("anna lena maria", 11), "anna lena…");
        assert_eq!(shortened("Ünïcödé-Näme", 5), "Ünïc…");
    }
}

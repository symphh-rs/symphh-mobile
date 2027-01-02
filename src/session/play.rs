//! The queue, and the sound of it.

use std::borrow::Borrow;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::Context;
use symphh_engine::audio_info::{self, Converted, Facts, Line, Report};
use symphh_engine::config::{self, Playback, Repeat, Settings, SourceKind, StreamingFormat};
use symphh_engine::library::{Locator, Track, TrackKey};
use symphh_engine::player::{Audio, LONGEST_CUT};
use symphh_engine::scrobble::Listening;
use symphh_engine::sources::{self, Codec, Conversion, Fetched, Song, Waiting};

use super::keep::Bookmark;
use super::own::Own;
use super::{Entry, Lyrics, RowSwipe, Session, Sleep, TapPlays, Translation, standing};
use crate::deck::Deck;
use crate::heard::Heard;
use crate::look::material;
use crate::look::skip::To;
use crate::mixes::{self, Mix};
use crate::order;
use crate::phone;

/// How often a Jellyfin server is told that a song still plays.
const STILL_PLAYING_EVERY: Duration = Duration::from_secs(10);
/// How long closing the app may wait for a server to hear that the song is
/// over. On mobile data that takes longer than at home.
const LAST_WORD: Duration = Duration::from_secs(1);
/// After so many songs in a row that would not play, the music ends: then it
/// is not the songs.
const FAILED_AT_MOST: u32 = 3;
/// How long a song may be waited for before it is said.
const SAY_AFTER: Duration = Duration::from_millis(500);
/// A song put on this soon after another one is one of several that are passed
/// by, and is fetched only once it has been on for a moment.
const HURRY: Duration = Duration::from_millis(700);
const SETTLES: Duration = Duration::from_millis(350);
/// A song that breaks off this few seconds after the place where it did so
/// before gets no further by being asked for again.
const NO_FURTHER: f32 = 5.;

/// A fetched song, opened. Reading its first part takes a moment, so it is
/// done away from the screen where that can be.
struct Opened {
    audio: anyhow::Result<Audio>,
    song: Song,
    arrived: sources::Arrived,
}

fn open(fetched: Fetched, stop: &AtomicBool) -> Opened {
    let Fetched { song, arrived } = fetched;
    Opened { audio: song.open_unless(stop), song, arrived }
}

/// Open the song that is to follow, unless it would not open before: `failed`
/// keeps that. It would only fail again with every tick until the playing one
/// is over. What is wrong with it is said when its turn comes.
fn open_once(failed: &mut bool, open: impl FnOnce() -> Option<(anyhow::Result<Audio>, Option<Song>)>) -> Option<(Audio, Option<Song>)> {
    if *failed {
        return None;
    }
    match open()? {
        (Ok(audio), song) => Some((audio, song)),
        (Err(err), _) => {
            log::warn!("lining up the next song: {err:#}");
            *failed = true;
            None
        }
    }
}

/// For how many seconds the song that follows sounds over the end of one of
/// this length. Not on songs too short to carry two fades, and not where it
/// would not open (`failed`): the one that plays is then heard to its end.
fn overlap(length: f32, crossfade: f32, joined: bool, failed: bool) -> f32 {
    if !joined && !failed && length > crossfade * 2.5 { crossfade } else { 0. }
}

/// Where a song of this length stands once a pause has faded out. It goes on
/// for that long, but not past its end.
fn stands_at(place: f32, fade: f32, speed: f32, length: f32) -> f32 {
    let there = place + fade * speed;
    if length > 0. { there.min(length).max(place) } else { there }
}

/// The copy to ask a server for in place of a song's own file. `failed`: a
/// copy of this song was no use earlier in this run.
fn copy_to_ask(wanted: Option<Conversion>, track: &Track, server: bool, failed: bool) -> Option<Conversion> {
    wanted.filter(|copy| server && !failed && copy.wanted_for(track))
}

/// Whether the second song comes right after the first on the album of both.
fn is_next_on_album(song: &Track, next: &Track) -> bool {
    song.source_id == next.source_id
        && song.album == next.album
        && song.album_artist == next.album_artist
        && order::follows_on((song.disc, song.number), (next.disc, next.number))
}

/// Whether the song at `place` is heard as a part of its album: the one before
/// it in the queue, or the one behind it, is the one that is there on the album.
fn in_order(queue: &[impl Borrow<Track>], place: usize, shuffle: bool) -> bool {
    let joins = |first: usize| queue.get(first..first + 2).is_some_and(|two| is_next_on_album(two[0].borrow(), two[1].borrow()));
    !shuffle && (joins(place) || place.checked_sub(1).is_some_and(joins))
}

fn conversion(format: StreamingFormat, kbps: u32) -> Option<Conversion> {
    let codec = match format {
        StreamingFormat::Original => return None,
        StreamingFormat::Opus => Codec::Opus,
        StreamingFormat::Aac => Codec::Aac,
        StreamingFormat::Mp3 => Codec::Mp3,
    };
    Some(Conversion { codec, kbps })
}

impl Session {
    pub fn current(&self) -> Option<&Track> {
        self.queue.get(self.at).map(|song| &**song)
    }

    pub fn is_current(&self, track: &Track) -> bool {
        self.current().is_some_and(|now| now.source_id == track.source_id && now.locator == track.locator)
    }

    /// Seconds into the song, to the fraction.
    pub fn position(&self) -> f32 {
        if let Some(to) = self.wound_to() {
            return to;
        }
        if !self.playing || self.loading {
            return self.elapsed;
        }
        match self.deck.said() {
            Some(said) if !said.finished => said.position().as_secs_f32(),
            _ => self.elapsed,
        }
    }

    /// Whether the song is silent because it has yet to arrive, and has been
    /// for a moment.
    pub fn is_waiting(&self) -> bool {
        self.waits
    }

    /// How much of the song that is on is here, from its beginning on, as a
    /// part of the whole. 1 where none of it has to come, or nobody can tell.
    pub fn loaded(&self) -> f32 {
        // One that was paused before it began waits with the ones to follow.
        let begun = || {
            let key = self.current()?.key();
            self.preloaded.as_ref().filter(|(ahead, ..)| *ahead == key).map(|(_, _, fetched)| &fetched.song)
        };
        match self.playing_song.as_ref().or_else(begun) {
            Some(song) => song.loaded().unwrap_or(1.),
            None if self.loading => 0.,
            None => 1.,
        }
    }

    /// The song's length in seconds, 0 when it is not known.
    pub fn length(&self) -> f32 {
        self.current().map_or(0., |track| track.secs as f32)
    }

    /// How many seconds it goes on to sound, at the speed it has.
    pub(super) fn song_left(&self) -> f32 {
        (self.length() - self.position()).max(0.) / self.speed().max(0.25)
    }

    /// For how many seconds of the playing song's end the next one sounds
    /// over it.
    pub(super) fn passed_over(&self) -> f32 {
        let crossfade = self.settings.playback.crossfade;
        self.next_up.map_or(0., |next| overlap(self.length(), crossfade, self.is_joined(next), self.next_failed))
    }

    /// What the playing song is, on one line: "FLAC / 989 kbps / 44.1 kHz".
    pub fn quality(&self) -> Option<String> {
        let track = self.current()?;
        let converted = self.arrived.get(&track.key()).and_then(|arrived| Converted::of(arrived, track.secs));
        let rate = self.deck.said().and_then(|said| said.rate).filter(|_| !self.loading);
        let parts = audio_info::playing_parts(track, rate, converted.as_ref());
        (!parts.is_empty()).then(|| parts.join(" / "))
    }

    /// Samples for the visualiser, once it said that it watches.
    pub fn samples(&self) -> (Vec<f32>, u32) {
        self.deck.samples()
    }

    pub fn watch_sound(&self, on: bool) {
        self.deck.watch(on);
    }

    /// Whether another key is heard on the output there is.
    pub fn can_change_key(&self) -> bool {
        self.deck.can_change_key()
    }

    /// Have what is done to the sound written down, for `sound_path`.
    pub fn inspect_sound(&self, on: bool) {
        self.deck.inspect(on);
    }

    /// What the playing song goes through from its file to the headphones.
    /// Nothing before anything has played.
    pub fn sound_path(&self) -> Option<Report> {
        let (track, snapshot) = (self.current()?, self.deck.snapshot()?);
        let playback = &self.settings.playback;
        let mut report = audio_info::report(&Facts {
            track,
            playback,
            levelled: playback.levelling_in(track, self.in_order),
            volume: self.own.volume as f32 / 100.,
            snapshot: &snapshot,
            converted: self.arrived.get(&track.key()).and_then(|arrived| Converted::of(arrived, track.secs)),
        });
        let [file, _, _, volume, output] = &mut report.stages;
        file.lines.insert(0, Line { name: "From", value: self.name_of(&track.source_id).to_string(), dim: false });
        volume.lines.extend(phone::volume().map(|value| Line { name: "On the phone", value, dim: false }));
        // The phone says what the sound goes to, which its sound layer does not.
        if let Some(ears) = self.ears_known() {
            let system = std::mem::replace(&mut output.value, ears);
            output.hint = None;
            output.lines.insert(0, Line { name: "Handed to", value: system, dim: false });
        }
        Some(report)
    }

    /// Set the app's own volume, in percent. `write_settings` keeps it.
    pub fn set_volume(&mut self, percent: u32, cx: &mut Context<Self>) {
        self.try_own(|own| own.volume = percent.min(100), cx);
        self.deck.set_volume(self.own.volume as f32 / 100.);
    }

    /// How long pausing and going on fade, 0 where they do not.
    pub(super) fn pause_fade(&self) -> f32 {
        if self.settings.playback.fade_on_pause { self.own.fade_secs } else { 0. }
    }

    // ---- Putting songs on ----------------------------------------------

    fn of_library(&self, places: Vec<usize>) -> Vec<Track> {
        places
            .into_iter()
            .filter_map(|place| {
                let mut track = self.library.tracks.get(place)?.clone();
                track.cover = self.library.cover_of(place).cloned();
                Some(track)
            })
            .collect()
    }

    /// Replace the queue with these songs of the library and play the one at `start`.
    pub fn play(&mut self, places: Vec<usize>, start: usize, cx: &mut Context<Self>) {
        let queue = self.of_library(places);
        if queue.is_empty() {
            return;
        }
        self.end_along();
        self.forget_taken(cx);
        self.at = start.min(queue.len() - 1);
        self.asked = 0;
        self.queue = queue.into_iter().map(Entry::from).collect();
        self.heard = Heard::default();
        self.queue_rev += 1;
        self.start_current(None, cx);
    }

    /// A song in a list was tapped: one that is on goes on or stops, and with
    /// any other it is as the settings say.
    pub fn tapped(&mut self, list: &[usize], n: usize, cx: &mut Context<Self>) {
        let Some(&place) = list.get(n) else { return };
        let Some(track) = self.library.tracks.get(place) else { return };
        if self.is_current(track) {
            self.toggle(cx);
            return;
        }
        match self.own.tap_plays {
            TapPlays::List => self.play(list.to_vec(), n, cx),
            TapPlays::One => self.play(vec![place], 0, cx),
            TapPlays::Next if self.queue.is_empty() => self.play(vec![place], 0, cx),
            TapPlays::Next => {
                let title = track.title.clone();
                self.enqueue(vec![place], true, cx);
                if !self.company.leads() {
                    self.say(format!("Next: {title}"), cx);
                }
            }
        }
    }

    /// A song in a list was swiped to the side, for this.
    pub fn swiped(&mut self, key: &TrackKey, does: RowSwipe, cx: &mut Context<Self>) {
        let said = match does {
            RowSwipe::PlayNext => "Plays next",
            RowSwipe::Queue => "Added to the queue",
            RowSwipe::Like => {
                // First, so that it gives way to what is said when it goes wrong.
                self.say(if self.is_liked(key) { "No longer liked" } else { "Liked" }, cx);
                self.toggle_like(key.clone(), cx);
                return;
            }
            // The screens ask which one it is to be.
            RowSwipe::Nothing | RowSwipe::Playlist => return,
        };
        let Some(&place) = self.library.by_key.get(key) else { return };
        // In an empty queue it starts, and while somebody else chooses the
        // songs that is told of.
        if !self.queue.is_empty() && !self.company.leads() {
            self.say(said, cx);
        }
        self.enqueue(vec![place], does == RowSwipe::PlayNext, cx);
    }

    /// Mix songs once and play them in that order. The shuffle mode is left
    /// off: it would pick another song each time, whatever the queue shows.
    pub fn play_mixed(&mut self, places: Vec<usize>, cx: &mut Context<Self>) {
        self.shuffle = false;
        let dice = &mut self.dice;
        let mixed = order::mixed(places, |below| dice.below(below));
        self.play(mixed, 0, cx);
    }

    /// Play a hand of songs dealt from the library.
    pub fn play_mix(&mut self, mix: Mix, cx: &mut Context<Self>) {
        let dice = &mut self.dice;
        let (places, said) = mixes::dealt(mix, &self.library, |below| dice.below(below));
        if !places.is_empty() {
            // They are in the order they are meant to be heard in.
            self.shuffle = false;
            self.play(places, 0, cx);
        }
        if let Some(said) = said {
            self.say(said, cx);
        }
    }

    /// Put songs in the queue: right after the playing one, or at the end.
    /// With nothing queued they start to play. While somebody else chooses the
    /// songs they are for afterwards.
    pub fn enqueue(&mut self, places: Vec<usize>, next: bool, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            self.play(places, 0, cx);
            return;
        }
        let added = self.of_library(places);
        if let Some(own) = self.company.kept_mut() {
            self.queue_rev += 1;
            own.rev = self.queue_rev;
            own.add(added, next);
            self.say("Added to your own queue, for when you leave.", cx);
            return;
        }
        let mut place = self.queue.len();
        if next && !added.is_empty() {
            let gives_way = |lined_up: &usize| order::gives_way(self.at, self.asked, *lined_up, self.shuffle);
            if let Some(lined_up) = self.lined_up_at().filter(gives_way)
                && !self.unline()
            {
                // It can't be taken back, so it is heard first.
                self.bring_next(lined_up);
            }
            let put = order::put_next(self.at, self.asked, self.lined_up_at(), added.len());
            (place, self.asked) = (put.place.min(place), put.asked);
            self.next_up = put.lined_up;
        }
        self.queue.splice(place..place, added.into_iter().map(Entry::from));
        self.queue_changed(cx);
    }

    /// The place of the song handed to the player to follow the playing one.
    pub(super) fn lined_up_at(&self) -> Option<usize> {
        self.next_up.filter(|_| self.lined_up.is_some())
    }

    /// The song at `place` in the queue is the one that is on from here.
    fn go_to(&mut self, place: usize) {
        if (self.at + 1..=self.at + self.asked).contains(&place)
            && let Some(song) = self.queue.get(place)
        {
            self.heard.asked_for(song.id);
        }
        self.asked = order::still_asked(self.at, self.asked, place);
        self.at = place;
    }

    /// Play the song at a place in the queue.
    pub fn play_queued(&mut self, place: usize, cx: &mut Context<Self>) {
        if place < self.queue.len() && !self.company.leads() {
            self.at = place;
            self.asked = 0;
            self.start_current(None, cx);
        }
    }

    pub fn move_queued(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.company.leads() || !self.may_change(cx) {
            return;
        }
        if let Some(now) = order::moved(&mut self.queue, self.at, self.asked, from, to) {
            (self.at, self.asked) = now;
            self.queue_changed(cx);
        }
    }

    /// Have a song that is queued already play next.
    pub fn play_queued_next(&mut self, place: usize, cx: &mut Context<Self>) {
        if self.company.leads() || place >= self.queue.len() || place == self.at {
            return;
        }
        // It may be the very one that is lined up.
        if self.lined_up_at() != Some(place) && !self.may_change(cx) {
            return;
        }
        self.bring_next(place);
        self.queue_changed(cx);
    }

    /// Move a queued song right behind the playing one, as one asked for. If a
    /// song is lined up, it is this one.
    fn bring_next(&mut self, place: usize) {
        let to = order::right_behind(self.at, place);
        if let Some(now) = order::moved(&mut self.queue, self.at, self.asked, place, to) {
            (self.at, self.asked) = now;
        }
        self.asked = self.asked.max(1);
        if self.lined_up.is_some() {
            self.next_up = Some(self.at + 1);
        }
    }

    /// Whether the person can change the order of the queue now. They are told
    /// if not: it is only for the last seconds of a song.
    pub(super) fn may_change(&mut self, cx: &mut Context<Self>) -> bool {
        let may = self.unline();
        if !may {
            self.say("The next song is about to start. Change the queue once it plays.", cx);
        }
        may
    }

    pub(super) fn queue_changed(&mut self, cx: &mut Context<Self>) {
        self.queue_rev += 1;
        self.plan_next(cx);
        cx.notify();
    }

    /// Make sure that no song is handed to the player to follow the playing
    /// one. That is done in a song's last seconds, and cannot be taken back,
    /// only cut off together with the playing one: which is then put on again
    /// where it is. False when that cannot be, as with a song that has not all
    /// arrived; then the queue has to stay as it is for those seconds.
    pub(super) fn unline(&mut self) -> bool {
        if self.lined_up.is_none() {
            return true;
        }
        if self.deck.said().is_some_and(|said| said.loaded <= 1) {
            // The playing one is over, and the other sounds already.
            return false;
        }
        let at = Duration::from_secs_f32(self.position());
        let Some(track) = self.current().cloned() else { return false };
        let opened = match (&track.locator, &self.playing_song) {
            (Locator::File(path), _) => Audio::from_file(path),
            (_, Some(song)) if song.is_here() => song.open(),
            _ => return false,
        };
        let audio = match opened {
            Ok(audio) => audio,
            Err(err) => {
                log::warn!("putting the song on again: {err:#}");
                return false;
            }
        };
        self.deck.play(audio, self.gain_of(&track, self.in_order), 0., Some(at), !self.playing);
        self.lined_up = None;
        self.next_up = None;
        true
    }

    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() {
            return;
        }
        let next = match self.repeat() {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.change_settings(|settings| settings.playback.repeat = next, cx);
        self.plan_next(cx);
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() {
            return;
        }
        self.shuffle = !self.shuffle;
        self.heard_anew();
        self.in_order = in_order(&self.queue, self.at, self.shuffle);
        self.next_in_order = self.next_up.is_some_and(|next| in_order(&self.queue, next, self.shuffle));
        self.level_anew();
        self.plan_next(cx);
        self.publish();
        cx.notify();
    }

    // ---- Transport -----------------------------------------------------
    //
    // While somebody else chooses the songs, Play and Pause are all there is.

    /// Whether it plays, or will as soon as the song has been fetched. What a
    /// play button goes by.
    pub fn is_going(&self) -> bool {
        self.playing || (self.loading && !self.held)
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.set_playing(!self.is_going(), cx);
    }

    pub fn set_playing(&mut self, on: bool, cx: &mut Context<Self>) {
        let fade = self.pause_fade();
        if self.company.leads() {
            self.forget_stops();
            if on && !self.is_going() {
                self.stir();
            }
            self.set_along(on, fade, cx);
            return;
        }
        if on == self.is_going() || self.current().is_none() {
            return;
        }
        // Asked for by hand now, whatever a call left waiting.
        self.interrupted = false;
        self.hearing.stopped = false;
        if on {
            self.stir();
        }
        if self.loading {
            self.hold(!on, cx);
            return;
        }
        self.hearing.silenced = false;
        if on && !self.on_deck {
            // Nothing is loaded: the app has just started, or the queue ran
            // out. A song from last time goes on where it was.
            let at = self.resume_at.take();
            self.start_current(at, cx);
            return;
        }
        self.sound_goes(on, fade, cx);
    }

    /// Asked for by hand now, whatever a call, headphones or the phone's
    /// volume left waiting.
    pub(super) fn forget_stops(&mut self) {
        self.interrupted = false;
        self.hearing.stopped = false;
        self.hearing.silenced = false;
    }

    /// Go on with the song the player holds, or pause it.
    pub(super) fn sound_goes(&mut self, on: bool, fade: f32, cx: &mut Context<Self>) {
        if on {
            self.deck.resume(fade);
        } else {
            // On its way to where it is wound to, it has not played so far.
            let winds = self.wound_to().is_some();
            self.elapsed = self.position();
            // While it fades it goes on, and where it ends up is what is told.
            let moves = self.sounds_at.is_none() && self.deck.said().is_none_or(|said| !said.waiting);
            if self.playing && moves && !winds {
                self.elapsed = stands_at(self.elapsed, fade, self.speed(), self.length());
            }
            self.deck.pause(fade);
            if !winds {
                self.heard_until(Duration::from_secs_f32(self.elapsed));
            }
        }
        self.playing = on;
        self.tell_paused(!on);
        self.publish();
        cx.notify();
    }

    /// Have the song that is on its way wait when it comes, or not after all.
    fn hold(&mut self, held: bool, cx: &mut Context<Self>) {
        self.held = held;
        if held { self.deck.stop() } else { self.deck.wait_for_song() }
        self.publish();
        cx.notify();
    }

    /// Pause at once: the sound was taken away.
    pub(super) fn halt(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() {
            self.set_along(false, 0., cx);
            return;
        }
        if self.loading {
            self.hold(true, cx);
        }
        if self.playing {
            self.sound_goes(false, 0., cx);
        }
    }

    /// Go to the next song, asked for by hand.
    pub fn next(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() {
            return;
        }
        let Some(to) = self.follower(false) else { return };
        let playback = &self.settings.playback;
        let blend = playback.crossfade;
        if playback.crossfade_on_skip
            && blend > 0.
            && self.playing
            && let Some((audio, song)) = self.ready_audio(to)
        {
            self.stir();
            self.blend_to(to, audio, song, blend, false, cx);
            return;
        }
        self.go_to(to);
        self.start_current(None, cx);
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() || self.company.leads() {
            return;
        }
        let elapsed = if self.own.previous_restarts { self.position() as u32 } else { 0 };
        let to = self.goes_back(elapsed);
        self.go_to(to);
        self.start_current(None, cx);
    }

    /// Go so many seconds on in the song, or back.
    pub fn jump(&mut self, by: f32, cx: &mut Context<Self>) {
        self.seek(self.position() + by, cx);
    }

    /// A finger pushed to the song before or after. Unlike with the button,
    /// the one before is that also when this one has played for a while.
    pub fn skip(&mut self, to: To, cx: &mut Context<Self>) {
        match to {
            To::Next => self.next(cx),
            To::Previous if self.queue.is_empty() || self.company.leads() => {}
            To::Previous => {
                let to = self.goes_back(0);
                self.go_to(to);
                self.start_current(None, cx);
            }
        }
    }

    /// Go to a point in the song, in seconds.
    pub fn seek(&mut self, to: f32, cx: &mut Context<Self>) {
        let length = self.length();
        if length == 0. || self.loading || self.company.leads() {
            return;
        }
        let to = to.clamp(0., (length - 1.).max(0.));
        if self.playing && self.deck.said().is_some_and(|said| said.finished) {
            // It has only just run out, and the next one is about to start.
            return;
        }
        if self.on_deck {
            self.move_to(Duration::from_secs_f32(to), cx);
            return;
        }
        // Nothing is loaded to seek in: Play takes the song up from here.
        self.elapsed = to;
        self.resume_at = (to > 0.).then_some(to);
        self.moved(cx);
    }

    /// Go to another place in the song the player holds.
    pub(super) fn move_to(&mut self, place: Duration, cx: &mut Context<Self>) {
        self.elapsed = place.as_secs_f32();
        self.deck.seek(place);
        if let Some(listening) = &mut self.listening {
            listening.moved_to(place);
        }
        self.moved(cx);
    }

    /// Show the new place. The phone is told when winding ends, once.
    fn moved(&mut self, cx: &mut Context<Self>) {
        if self.wind.is_none() {
            self.publish();
        }
        cx.notify();
    }

    pub(super) fn stop(&mut self) {
        self.song_over();
        self.song_no += 1;
        self.deck.stop();
        self.playing = false;
        self.loading = false;
        self.elapsed = 0.;
        self.wind = None;
        self.next_up = None;
        self.lined_up = None;
        self.keep_hold(None);
        self.on_deck = false;
    }

    /// How long the song that is on has yet to stay on before a server is asked
    /// for anything of it. Nothing unless it is one of several in a row.
    pub(super) fn settles(&self) -> Duration {
        let on_for = self.put_on_at.map_or(SETTLES, |put_on| put_on.elapsed());
        if self.hurried { SETTLES.saturating_sub(on_for) } else { Duration::ZERO }
    }

    /// Forget what belonged to the song before. Leaves the sound alone.
    pub(super) fn begin_song(&mut self, cx: &mut Context<Self>) {
        self.song_over();
        self.song_no += 1;
        self.loading = false;
        self.waiting = None;
        self.hurried = self.put_on_at.replace(Instant::now()).is_some_and(|before| before.elapsed() < HURRY);
        self.taken_up = None;
        self.elapsed = 0.;
        self.wind = None;
        self.lined_up = None;
        self.next_up = None;
        self.take_out_left();
        self.in_order = in_order(&self.queue, self.at, self.shuffle);
        self.lyrics = Lyrics::Unloaded;
        self.readings.clear();
        self.ruby.clear();
        self.english.clear();
        self.language = None;
        self.translation = Translation::None;
        self.lyric_timing = Default::default();
        self.lyrics_online = None;
        self.lyrics_own = false;
        // An answer that is still on its way is about the song before.
        self.asking.anew();
        self.lyrics_rev += 1;
        self.sleep_through();
        self.update_scheme(cx);
        cx.notify();
    }

    /// Start the song at `at` in the queue, `from` this many seconds in,
    /// because someone asked for it.
    fn start_current(&mut self, from: Option<f32>, cx: &mut Context<Self>) {
        self.stir();
        self.on_its_own = false;
        self.failed = 0;
        self.put_on(from, cx);
    }

    /// Start the song of whoever is listened along with, where they are in it.
    /// Nobody here asked for it, so music on its way down for the night still is.
    pub(super) fn start_theirs(&mut self, cx: &mut Context<Self>) {
        self.on_its_own = false;
        self.failed = 0;
        self.put_on(None, cx);
    }

    fn put_on(&mut self, from: Option<f32>, cx: &mut Context<Self>) {
        if self.playing {
            let fade = self.own.cuts().0.min(LONGEST_CUT);
            self.fades_until = Some(Instant::now() + Duration::from_secs_f32(fade));
        }
        self.deck.wait_for_song();
        self.on_deck = false;
        self.playing = false;
        self.held = false;
        self.resume_at = None;
        self.interrupted = false;
        self.hearing.stopped = false;
        self.begin_song(cx);
        self.note_heard();
        self.elapsed = self.company.place().or(from).unwrap_or(0.);
        let Some(track) = self.current().cloned() else { return };
        match self.ready_audio(self.at) {
            Some((audio, song)) => {
                self.keep_hold(song);
                self.launch(audio, 0., from, cx);
            }
            None => self.fetch_current(track, from, cx),
        }
    }

    /// This is what holds the song that is on. What held the one before is let
    /// go of, and if that was still on its way it stops coming. The engine has
    /// it for some minutes more, for when it is gone back to.
    fn keep_hold(&mut self, song: Option<Song>) {
        self.coming = matches!(&song, Some(Song::Arriving(song)) if !song.is_over());
        self.playing_song = song;
    }

    /// Cross over to the song at `to` while the one before it fades out.
    /// `on_its_own`: that one has played to its end, and was not skipped.
    fn blend_to(
        &mut self,
        to: usize,
        audio: anyhow::Result<Audio>,
        song: Option<Song>,
        seconds: f32,
        on_its_own: bool,
        cx: &mut Context<Self>,
    ) {
        if on_its_own {
            self.song_ended();
        } else {
            self.failed = 0;
        }
        self.go_to(to);
        self.on_its_own = on_its_own;
        self.begin_song(cx);
        self.note_heard();
        self.keep_hold(song);
        self.launch(audio, seconds, None, cx);
    }

    /// Fetch the song and start it as soon as there is enough of it. A
    /// converted copy that comes and cannot be played is given up for the
    /// song's own file, once.
    fn fetch_current(&mut self, track: Track, from: Option<f32>, cx: &mut Context<Self>) {
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.deck.stop();
            self.publish();
            self.say("This song's source was removed.", cx);
            return;
        };
        self.loading = true;
        // The new song shows right away, while it is still fetched. The phone
        // may be locked by the time it is here, and Android starts no service
        // for it then.
        self.publish();
        let song_no = self.song_no;
        let copy = self.conversion_for(&track);
        // Nothing else is to take up the line. This very song may be on its
        // way already, as the one that was to follow.
        self.keep_hold(None);
        self.preloading = None;
        self.waiting_next = None;
        let waiting = Waiting::default();
        let stop = waiting.stop();
        self.waiting = Some(waiting);
        let ahead = self.preloaded.take_if(|(_, _, fetched)| !fetched.song.is_here());
        let begun = ahead
            .filter(|(key, asked, fetched)| {
                *key == track.key() && self.will_do(*asked, &track) && fetched.song.broken().is_none()
            })
            .map(|(_, _, fetched)| fetched);
        let (limit, keep) = (self.cache_limit(), self.songs_in_use());
        let settles = if begun.is_none() { self.settles() } else { Duration::ZERO };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            // A server is not asked for songs that are only passed by.
            if !settles.is_zero() {
                executor.timer(settles).await;
            }
            let given_up = stop.clone();
            let task = executor.spawn({
                let track = track.clone();
                async move {
                    let fetched = match begun {
                        Some(fetched) => fetched,
                        None => sources::song(&source, &track, copy, limit, &keep, &stop)?,
                    };
                    anyhow::Ok(open(fetched, &stop))
                }
            });
            let result = task.await;
            this.update(cx, |this, cx| {
                // Something else was put on while this was on its way.
                if this.song_no != song_no || given_up.load(Ordering::Relaxed) {
                    return;
                }
                let copied = result.as_ref().is_ok_and(|opened| opened.arrived.converted);
                let audio = result.and_then(|opened| {
                    let (audio, song) = this.take_in(&track, opened);
                    this.keep_hold(Some(song));
                    audio
                });
                if let (Err(err), true) = (&audio, copied) {
                    log::warn!("a converted copy would not play ({err:#}); fetching the song itself");
                    this.fetch_current(track, from, cx);
                    return;
                }
                this.loading = false;
                this.launch(audio, 0., from, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Note what an opened song turned out to be. A copy that was no use is
    /// remembered, so that none is asked for again.
    fn take_in(&mut self, track: &Track, opened: Opened) -> (anyhow::Result<Audio>, Song) {
        let Opened { audio, song, arrived } = opened;
        let key = track.key();
        if arrived.fell_back || (arrived.converted && audio.is_err()) {
            self.unconvertible.insert(key.clone());
        }
        self.arrived.insert(key, arrived);
        (audio, song)
    }

    /// Hand a song to the player and settle what goes with it.
    fn launch(&mut self, audio: anyhow::Result<Audio>, blend: f32, from: Option<f32>, cx: &mut Context<Self>) {
        match audio {
            // Paused meanwhile, by hand or by a call. Play starts it.
            Ok(_) if std::mem::take(&mut self.held) => {
                self.elapsed = from.unwrap_or(0.);
                self.resume_at = from;
                // It goes on coming, and is there for when it is played.
                if let (Some(track), Some(song)) = (self.current().cloned(), self.playing_song.take())
                    && let Some(arrived) = self.arrived.get(&track.key()).cloned()
                {
                    self.preloaded = Some((track.key(), self.conversion_for(&track), Fetched { song, arrived }));
                }
                self.coming = false;
            }
            Ok(audio) => {
                // Whoever is listened along with went on while it was fetched.
                let from = self.company.place().or(from);
                let gain = self.current().map_or(0., |track| self.gain_of(track, self.in_order));
                self.deck.play(audio, gain, blend, from.map(Duration::from_secs_f32), false);
                self.elapsed = from.unwrap_or(0.);
                self.on_deck = true;
                self.playing = true;
                self.failed = 0;
                // Put on from a place in it, it cuts the one before off.
                let until = self.fades_until.take().filter(|until| blend == 0. && from.is_none() && *until > Instant::now());
                self.song_started(until);
                self.plan_next(cx);
            }
            Err(err) => {
                let paused = std::mem::take(&mut self.held);
                self.deck.stop();
                self.on_deck = false;
                self.playing = false;
                let title = self.current().map(|track| track.title.clone()).unwrap_or_default();
                log::warn!("playing {title}: {err:#}");
                self.say(format!("“{title}” could not be played. {}", super::plainly(&format!("{err:#}"))), cx);
                self.failed += 1;
                if let Some(at) = from.filter(|at| *at > 0.) {
                    // It was lost half-way. Play tries again from there.
                    self.elapsed = at;
                    self.resume_at = from;
                } else if self.on_its_own && !paused && self.failed < FAILED_AT_MOST {
                    // One bad song does not end the music.
                    self.move_on(cx);
                    return;
                }
            }
        }
        self.publish();
        cx.notify();
    }

    // ---- What comes next -----------------------------------------------

    fn is_server(&self, track: &Track) -> bool {
        self.source(&track.source_id).is_some_and(|source| !matches!(source.kind, SourceKind::Local { .. }))
    }

    fn conversion_for(&self, track: &Track) -> Option<Conversion> {
        self.conversion_on(self.metered, track)
    }

    /// What it is asked for as on that kind of network.
    fn conversion_on(&self, metered: bool, track: &Track) -> Option<Conversion> {
        let mobile = self.own.mobile_format.filter(|_| metered);
        let wanted = match mobile {
            Some(format) => conversion(format, self.own.mobile_bitrate),
            None => self.settings.conversion(),
        };
        copy_to_ask(wanted, track, self.is_server(track), self.unconvertible.contains(&track.key()))
    }

    /// Whether what was fetched as `asked` will do. Fetched before the network
    /// was another, it does: it is here, and to fetch it again would cost more.
    fn will_do(&self, asked: Option<Conversion>, track: &Track) -> bool {
        asked == self.conversion_on(false, track) || asked == self.conversion_on(true, track)
    }

    fn gain_of(&self, track: &Track, in_order: bool) -> f32 {
        self.settings.playback.levelling_in(track, in_order).db
    }

    /// Have the song that is on, and the one lined up, as loud as they are to
    /// be now.
    fn level_anew(&mut self) {
        let playing = self.current().map_or(0., |track| self.gain_of(track, self.in_order));
        let next = self.lined_up_at().and_then(|next| self.queue.get(next));
        let next = next.map(|track| self.gain_of(track, self.next_in_order));
        self.deck.set_gains(playing, next);
    }

    /// The sound follows the settings, also the song that is on.
    pub(super) fn playback_changed(&mut self, before: &Playback, cx: &mut Context<Self>) {
        let now = self.settings.playback.clone();
        if now.effects != before.effects {
            self.note_tuning();
            self.deck.set_effects(now.effects.clone());
        }
        if (now.speed, now.keep_pitch) != (before.speed, before.keep_pitch) {
            self.elapsed = self.position();
            self.deck.set_speed(self.speed(), now.keep_pitch);
            self.publish();
        }
        if now.semitones != before.semitones {
            self.deck.set_key(now.semitones);
        }
        let level = |playback: &Playback| {
            (playback.levelling, playback.album_in_order_only, playback.levelling_preamp, playback.unlevelled_gain)
        };
        if level(&now) != level(before) {
            self.level_anew();
        }
        if (now.crossfade > 0.) != (before.crossfade > 0.) || now.gapless != before.gapless {
            self.plan_next(cx);
        }
    }

    /// Change what songs from servers are fetched as. The next one, which may
    /// be here already, is fetched anew.
    pub fn stream_as(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.change_settings(change, cx);
        self.plan_next(cx);
    }

    /// The same for mobile data.
    pub fn stream_mobile(&mut self, change: impl FnOnce(&mut Own), cx: &mut Context<Self>) {
        self.change_own(change, cx);
        self.plan_next(cx);
    }

    fn cache_limit(&self) -> Option<u32> {
        self.settings.song_cache.then_some(self.settings.song_cache_mb)
    }

    /// Files in the song cache that must stay: the playing one and the next.
    pub(super) fn songs_in_use(&self) -> Vec<PathBuf> {
        let next = self.preloaded.iter().map(|(_, _, fetched)| &fetched.song);
        let lined_up = self.lined_up.iter().flatten();
        self.playing_song.iter().chain(lined_up).chain(next).filter_map(Song::file).collect()
    }

    /// Whether a queued song can start at once: a file, or one already here
    /// as the settings now ask for it.
    fn is_ready(&self, place: usize) -> bool {
        self.queue.get(place).is_some_and(|track| match &track.locator {
            Locator::File(_) => true,
            _ => self.preloaded.as_ref().is_some_and(|(key, asked, fetched)| {
                *key == track.key() && self.will_do(*asked, track) && fetched.song.is_here()
            }),
        })
    }

    /// The sound of a queued song, if it can be had without waiting, and what
    /// holds the song where it is from a server.
    fn ready_audio(&mut self, place: usize) -> Option<(anyhow::Result<Audio>, Option<Song>)> {
        let track = self.queue.get(place)?.clone();
        if let Locator::File(path) = &track.locator {
            return Some((Audio::from_file(path), None));
        }
        if !self.is_ready(place) {
            return None;
        }
        let (_, _, fetched) = self.preloaded.take()?;
        let copy = fetched.arrived.converted;
        match self.take_in(&track, open(fetched, &AtomicBool::new(false))) {
            // A copy that will not play: the song itself is fetched in its turn.
            (Err(err), _) if copy => {
                log::warn!("a converted copy would not play ({err:#}); the song itself is fetched");
                None
            }
            (audio, song) => Some((audio, Some(song))),
        }
    }

    /// The same for the one that is to follow, see `open_once`.
    fn open_next(&mut self, next: usize) -> Option<(Audio, Option<Song>)> {
        let mut failed = self.next_failed;
        let opened = open_once(&mut failed, || self.ready_audio(next));
        self.next_failed = failed;
        opened
    }

    /// Settle what plays after this song and have it here in time. Called when
    /// a song starts and whenever something changes the answer.
    pub(super) fn plan_next(&mut self, cx: &mut Context<Self>) {
        // Once the next song is handed to the player the plan is fixed.
        if self.lined_up.is_some() {
            return;
        }
        self.next_failed = false;
        // Nobody here knows what somebody else will play next.
        if self.company.leads() {
            self.next_up = None;
            return;
        }
        self.next_up = self.follower(true);
        if self.next_up.is_none() && self.own.goes_on && self.add_others() {
            self.next_up = self.follower(true);
            cx.notify();
        }
        let Some(track) = self.next_up.and_then(|place| self.queue.get(place)).cloned() else { return };
        if matches!(track.locator, Locator::File(_)) {
            return;
        }
        let wanted = (track.key(), self.conversion_for(&track));
        let fits = |key: &TrackKey, asked: Option<Conversion>| *key == wanted.0 && self.will_do(asked, &track);
        let here = self.preloaded.as_ref().is_some_and(|(key, asked, _)| fits(key, *asked));
        if here || self.preloading.as_ref().is_some_and(|(key, asked)| fits(key, *asked)) {
            return;
        }
        // The playing song has the line to itself until all of it is here.
        if self.coming {
            return;
        }
        let Some(source) = self.source(&track.source_id).cloned() else { return };
        let (limit, keep) = (self.cache_limit(), self.songs_in_use());
        // Held in memory, it waits beside the playing one. Where the two
        // would be too much, it is fetched when its turn comes.
        let kbps = wanted.1.map_or(track.bitrate.unwrap_or(0), |copy| copy.kbps);
        let expected = kbps as usize * 125 * track.secs as usize;
        let held = self.playing_song.as_ref().map_or(0, Song::in_memory);
        if limit.is_none() && held + expected > sources::SONG_MEMORY_BUDGET {
            return;
        }
        self.preloading = Some(wanted.clone());
        let waiting = Waiting::default();
        let (stop, given_up) = (waiting.stop(), waiting.stop());
        self.waiting_next = Some(waiting);
        let task = cx.background_executor().spawn({
            let (track, copy) = (track.clone(), wanted.1);
            async move { sources::song(&source, &track, copy, limit, &keep, &stop) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Another may be the one to follow by now.
                if this.preloading.as_ref() != Some(&wanted) || given_up.load(Ordering::Relaxed) {
                    return;
                }
                this.preloading = None;
                let (key, copy): (TrackKey, _) = wanted;
                match result {
                    _ if !this.will_do(copy, &track) => {}
                    // The size was a guess from the bitrate; this is the real one.
                    Ok(fetched) if limit.is_none() && held + fetched.song.in_memory() > sources::SONG_MEMORY_BUDGET => {}
                    Ok(fetched) => this.preloaded = Some((key, copy, fetched)),
                    Err(err) => {
                        log::warn!("fetching the next song: {err:#}");
                        this.plan_again(cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Put songs of the library behind the last of the queue, by chance, and
    /// ones that are not in it if there are any. False where there are none.
    fn add_others(&mut self) -> bool {
        const MANY: usize = 25;
        let queued: HashSet<TrackKey> = self.queue.iter().map(|song| song.key()).collect();
        // One of a source just switched off is still in the library.
        let shown = self.library.tracks.iter().take(self.library.shown_tracks).filter(|track| self.is_on(&track.source_id));
        let (known, new): (Vec<&Track>, Vec<&Track>) = shown.partition(|track| queued.contains(&track.key()));
        let from = if new.is_empty() { known } else { new };
        let dice = &mut self.dice;
        let mixed = order::mixed(from, |below| dice.below(below)).into_iter().take(MANY);
        let mut added: Vec<Entry> = mixed.cloned().map(Entry::from).collect();
        if added.is_empty() {
            return false;
        }
        self.queue.append(&mut added);
        self.queue_rev += 1;
        true
    }

    /// Whether the song at `next` follows the playing one on their album, and
    /// is to be joined to it whatever the crossfade is.
    fn is_joined(&self, next: usize) -> bool {
        let (Some(song), Some(next)) = (self.current(), self.queue.get(next)) else { return false };
        self.own.albums_whole && is_next_on_album(song, next)
    }

    /// The next song could not be fetched, which may be over in a moment: a
    /// phone goes from one network to another. Try again while this one plays.
    fn plan_again(&mut self, cx: &mut Context<Self>) {
        let song_no = self.song_no;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(15)).await;
            this.update(cx, |this, cx| {
                if this.song_no == song_no && this.playing {
                    this.plan_next(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // ---- Ten times a second --------------------------------------------

    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        self.follow_arrival(cx);
        self.show_arrival(cx);
        self.follow_wind(cx);
        self.follow_sound(cx);
        self.follow_wait(cx);
        if self.sounds_at.is_some_and(|at| Instant::now() >= at) {
            self.tell_started();
        }
        self.put_right();
        self.look_at_clock(cx);
        self.fade_to_sleep();
        self.ask_who_listens(cx);
        self.keep_along(cx);
        if self.wind.is_none() {
            self.save_queue(cx);
        }
        // Of one that is not heard yet it knows nothing that could be still so.
        if self.told.elapsed() >= STILL_PLAYING_EVERY && self.sounds_at.is_none() {
            let jellyfin = self.listening.as_ref().filter(|l| matches!(l.track.locator, Locator::Jellyfin(_)));
            if let Some(what) = jellyfin.map(|listening| listening.still(!self.playing)) {
                self.tell(what);
            }
        }
    }

    /// Songs come in while others play. Once all of the playing one is here,
    /// or no more of it will come, it is the next one's turn.
    fn follow_arrival(&mut self, cx: &mut Context<Self>) {
        let gone = self.preloaded.take_if(|(_, _, fetched)| fetched.song.broken().is_some());
        if let Some((key, _, fetched)) = gone {
            if fetched.song.broken().is_some_and(|broken| broken.cut_short) {
                self.unconvertible.insert(key);
                self.plan_next(cx);
            } else {
                self.plan_again(cx);
            }
        }
        let Some(Song::Arriving(song)) = self.playing_song.as_ref().filter(|_| self.coming) else { return };
        if !song.is_over() {
            return;
        }
        let size = song.size();
        self.coming = false;
        // Its size, and with it its bitrate, may not have been known before.
        if let Some(key) = self.current().map(Track::key)
            && let (Some(arrived), Some(size)) = (self.arrived.get_mut(&key), size)
        {
            arrived.bytes = size;
        }
        self.plan_next(cx);
        cx.notify();
    }

    /// The seek bar shows how much of the song is here, also while it stands
    /// still. In steps of about a pixel.
    fn show_arrival(&mut self, cx: &mut Context<Self>) {
        const STEPS: f32 = 400.;
        let loaded = (self.loaded() * STEPS) as u16;
        if loaded != self.shown_loaded {
            self.shown_loaded = loaded;
            cx.notify();
        }
    }

    /// Say that a song is waited for, once that has taken a moment.
    fn follow_wait(&mut self, cx: &mut Context<Self>) {
        let silent = (self.loading && !self.held)
            || (self.playing && self.deck.said().is_some_and(|said| said.waiting));
        self.silent_since = if silent { self.silent_since.or_else(|| Some(Instant::now())) } else { None };
        let waits = self.silent_since.is_some_and(|since| since.elapsed() >= SAY_AFTER);
        if waits != self.waits {
            self.waits = waits;
            self.publish();
            cx.notify();
        }
    }

    /// No more of the song comes, and all that came has been played. Ask for
    /// it again, and go on from here.
    fn take_up_again(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current().cloned() else { return };
        let at = self.elapsed;
        let broken = self.playing_song.as_ref().and_then(Song::broken);
        if broken.as_ref().is_some_and(|broken| broken.cut_short) {
            // The same copy would end here again: the song's own file it is.
            self.unconvertible.insert(track.key());
        } else if self.taken_up.is_some_and(|before| (at - before).abs() < NO_FURTHER) {
            let why = broken.map_or("The connection to the server was lost.".into(), |broken| broken.why);
            self.launch(Err(anyhow::anyhow!(why)), 0., Some(at), cx);
            return;
        }
        log::warn!("the song broke off at {at} seconds; it is asked for again");
        self.taken_up = Some(at);
        self.song_over();
        self.deck.wait_for_song();
        self.on_deck = false;
        self.playing = false;
        self.fetch_current(track, Some(at), cx);
    }

    /// Notice how far the sound has got, and move from one song to the next.
    fn follow_sound(&mut self, cx: &mut Context<Self>) {
        // First how things stand, then what went wrong: a failure is written
        // down before the order that failed counts as carried out.
        if self.deck.is_stuck() {
            self.replace_deck(cx);
            return;
        }
        let said = self.deck.said();
        for trouble in self.deck.troubles() {
            self.say(trouble, cx);
        }
        let Some(said) = said else { return };
        if !self.playing || self.loading {
            return;
        }
        if !said.open || said.lost {
            // No output to play on. Play opens it again.
            self.elapsed = said.position().as_secs_f32().max(self.elapsed);
            self.playing = false;
            // Or it would sound again by itself once there is one.
            self.deck.pause(0.);
            if !said.open {
                self.on_deck = false;
                self.resume_at = Some(self.elapsed);
            }
            self.tell_paused(true);
            self.publish();
            cx.notify();
            if self.moves_on() {
                self.deck.output_stopped();
                self.go_on(cx);
            } else {
                self.rest_along();
            }
            return;
        }
        // The song lined up behind the last one is now the one that sounds.
        if self.lined_up.is_some() && said.loaded <= 1 {
            let song = self.lined_up.take().flatten();
            self.keep_hold(song);
            if let Some(next) = self.next_up.take() {
                self.song_ended();
                self.go_to(next);
                self.begin_song(cx);
                self.note_heard();
                // As it was lined up: that is how it sounds.
                self.in_order = self.next_in_order;
                self.playing = true;
                self.song_started(None);
                self.plan_next(cx);
                self.publish();
                // Its source may have been switched off once it was lined up.
                self.drop_hidden_songs(cx);
            }
            if self.sleep.count_song() {
                // It was lined up before there was a timer.
                self.set_playing(false, cx);
            }
            return;
        }
        if said.finished {
            self.song_ended();
            let last = self.sleep.count_song();
            if self.company.leads() {
                self.song_over_along(last, cx);
            } else if last {
                self.rest_at_next(cx);
            } else {
                self.move_on(cx);
            }
            return;
        }
        let position = said.position();
        self.elapsed = position.as_secs_f32();
        if said.broken {
            self.take_up_again(cx);
            return;
        }
        self.heard_until(position);

        if self.wind.is_some() {
            // Wound near its end, the song may as well be wound back again.
            return;
        }
        let secs = self.length();
        // Nothing is to follow a song that the music ends with.
        let Some(next) = self.next_up.filter(|_| secs > 0. && self.sleep != Sleep::AfterSongs(1)) else { return };
        let playback = &self.settings.playback;
        let left = (secs - self.elapsed) / playback.speed.max(0.25);
        let joined = self.is_joined(next);
        if playback.crossfade > 0. && !joined {
            let over = overlap(secs, playback.crossfade, joined, self.next_failed);
            // It has to open first: from then on this one is on its way out.
            if over > 0.
                && left <= over
                && let Some((audio, song)) = self.open_next(next)
            {
                self.blend_to(next, Ok(audio), song, over, true, cx);
                self.sleep.count_song();
            }
        } else if (playback.gapless || joined)
            && self.lined_up.is_none()
            && left <= 4.
            && let Some((audio, song)) = self.open_next(next)
        {
            self.next_in_order = in_order(&self.queue, next, self.shuffle);
            let gain = self.queue.get(next).map_or(0., |track| self.gain_of(track, self.next_in_order));
            self.deck.line_up(audio, gain);
            self.lined_up = Some(song);
        }
    }

    /// The sound never came back from a call: the phone stopped its output in
    /// the middle of one. The thread is left to it, and a new one takes over,
    /// at rest where the song was.
    fn replace_deck(&mut self, cx: &mut Context<Self>) {
        log::error!("the sound is stuck; it is started anew");
        let playback = &self.settings.playback;
        let volume = self.own.volume as f32 / 100.;
        let (speed, keep_pitch, key) = (self.speed(), playback.keep_pitch, playback.semitones);
        self.deck = Deck::start(playback.effects.clone(), speed, keep_pitch, key, volume, self.own.cuts());
        self.rest_along();
        self.on_deck = false;
        self.lined_up = None;
        self.playing = false;
        self.resume_at = (self.elapsed > 0.).then_some(self.elapsed);
        self.tell_paused(true);
        self.publish();
        cx.notify();
    }

    /// The song has ended, and the music with it. The next is there for when
    /// it is to go on.
    fn rest_at_next(&mut self, cx: &mut Context<Self>) {
        let next = self.next_up.take().or_else(|| self.follower(true)).unwrap_or(0);
        self.go_to(next);
        self.stop();
        self.resume_at = None;
        self.begin_song(cx);
        self.publish();
    }

    /// The song has ended: go to the one planned, or rest at the queue's end.
    fn move_on(&mut self, cx: &mut Context<Self>) {
        match self.next_up.take().or_else(|| self.follower(true)) {
            Some(next) => {
                self.go_to(next);
                self.on_its_own = true;
                self.put_on(None, cx);
            }
            None => {
                if matches!(self.sleep, Sleep::AfterSongs(_)) {
                    // There are no more songs for it to count.
                    self.stay_awake(cx);
                }
                self.heard.round_over();
                self.stop();
                self.publish();
                cx.notify();
            }
        }
    }

    /// Take songs out of the queue whose source was switched off or removed.
    /// If the playing one is among them, the next one left takes over.
    pub(super) fn drop_hidden_songs(&mut self, cx: &mut Context<Self>) {
        // The songs of whoever is listened along with are its songs too.
        if self.following().is_some_and(|theirs| !self.is_on(&theirs.source_id)) {
            self.leave_along(cx);
            return;
        }
        let mut queue = std::mem::take(&mut self.queue);
        let gone = |track: &Entry| !self.is_on(&track.source_id);
        let thinned = order::thinned(&mut queue, self.at, self.asked, self.lined_up_at(), gone);
        self.queue = queue;
        let Some(thinned) = thinned else { return };
        self.queue_rev += 1;
        (self.at, self.asked) = (thinned.at, thinned.asked);
        self.next_up = thinned.lined_up;
        if !thinned.playing_went {
            self.plan_next(cx);
            cx.notify();
            return;
        }
        let follows = self.at < self.queue.len();
        let go_on = self.is_going()
            && !self.queue.is_empty()
            && (follows || self.repeat() == Repeat::All);
        if !follows {
            self.at = 0;
        }
        self.stop();
        self.resume_at = None;
        if go_on {
            self.start_current(None, cx);
        } else {
            self.begin_song(cx);
            self.publish();
        }
    }

    // ---- Telling others ------------------------------------------------

    /// Tell the song's server something about it, unless that is switched off.
    fn tell(&mut self, what: sources::PlayReport) {
        // It first has to know that the song is on.
        if self.sounds_at.take().is_some()
            && !matches!(what, sources::PlayReport::Started { .. })
            && let Some(started) = self.listening.as_ref().map(Listening::started)
        {
            self.tell(started);
        }
        if !self.settings.scrobble {
            return;
        }
        let Some(listening) = self.listening.as_ref().filter(|listening| listening.for_server()) else { return };
        let Some(source) = self.source(&listening.track.source_id) else { return };
        let converted = self.arrived.get(&listening.track).is_some_and(|arrived| arrived.converted);
        let speed = self.speed();
        self.reporter.set_speed(speed);
        self.reporter.tell(source, &listening.track.locator, what, converted);
        self.told = Instant::now();
        if let Some(listening) = &mut self.listening {
            standing::note(listening, what, speed, self.told);
        }
    }

    /// Tell a Navidrome server where the song stands, once that is not where
    /// the server takes it to be.
    pub(super) fn put_right(&mut self) {
        // Whoever listens along is not to jump with every step of winding.
        if self.loading || !self.settings.scrobble || self.wind.is_some() {
            return;
        }
        let waiting = match self.deck.said() {
            _ if !self.playing => false,
            Some(said) if said.open && !said.lost && !said.finished => said.waiting,
            // It has yet to do what it was told, or is done with the song.
            _ => return,
        };
        let Some(sounding) = standing::sounds(self.playing, waiting, self.waits) else { return };
        let (place, speed) = (Duration::from_secs_f32(self.position()), self.speed());
        let Some(listening) = &mut self.listening else { return };
        if let Some(what) = standing::put_right(listening, place, sounding, speed, Instant::now()) {
            self.tell(what);
        }
    }

    fn tell_paused(&mut self, paused: bool) {
        if let Some(what) = self.listening.as_ref().map(|listening| listening.paused(paused)) {
            self.tell(what);
        }
    }

    /// The song is on, and is heard from `sounds_at`, if that is not at once.
    fn song_started(&mut self, sounds_at: Option<Instant>) {
        let at = Duration::from_secs_f32(self.elapsed);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        self.listening = self.current().map(|track| Listening::begin(track, at, now.as_millis() as u64));
        self.sounds_at = sounds_at;
        if sounds_at.is_none() {
            self.tell_started();
        }
    }

    fn tell_started(&mut self) {
        if let Some(what) = self.listening.as_ref().map(Listening::started) {
            self.tell(what);
        }
    }

    /// The song has got this far by playing, which may count as played.
    fn heard_until(&mut self, place: Duration) {
        if let Some(what) = self.listening.as_mut().and_then(|listening| listening.reached(place)) {
            self.note_play();
            self.tell(what);
        }
    }

    fn song_ended(&mut self) {
        if let Some(what) = self.listening.as_mut().and_then(Listening::ended) {
            self.note_play();
            self.tell(what);
        }
    }

    fn song_over(&mut self) {
        // Of one that was never heard its server knows nothing.
        let unheard = self.sounds_at.take().is_some();
        if let Some(what) = self.listening.as_ref().filter(|_| !unheard).map(Listening::over) {
            self.tell(what);
        }
        self.listening = None;
    }

    /// The app is about to be gone. The song's server hears that the song is
    /// over, or it would go on showing it, and whoever listens along would
    /// play on by themselves. The sound does not wait for that.
    pub(super) fn close(&mut self) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        self.deck.stop();
        self.song_over();
        self.reporter.finish(LAST_WORD);
    }

    /// The song counts as played: into the record kept on the phone.
    fn note_play(&mut self) {
        let Some(listening) = &self.listening else { return };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        self.history.record(&listening.track, now.as_secs() as i64);
        self.history_rev += 1;
        if let Err(err) = config::save_history(&self.history) {
            log::warn!("the record of what was played was not saved: {err:#}");
        }
    }

    /// Tell servers what plays, or stop telling them. Off: the server is
    /// first told that the song is over, so that it does not go on showing it.
    pub fn set_scrobbling(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on && let Some(what) = self.listening.as_ref().map(Listening::over) {
            self.tell(what);
        }
        self.change_settings(|settings| settings.scrobble = on, cx);
        if on && let Some(what) = self.listening.as_ref().map(Listening::started) {
            self.tell(what);
            if !self.playing {
                self.tell_paused(true);
            }
        }
    }

    /// What the lock screen shows.
    pub(super) fn publish(&self) {
        phone::show(self.current().map(|track| phone::NowPlaying {
            title: &track.title,
            artist: &track.artist,
            album: &track.album,
            secs: track.secs,
            position: self.position(),
            going: self.is_going(),
            playing: self.playing && !self.waits,
            speed: self.speed(),
            cover: track.cover.as_deref().filter(|cover| self.own.notice_cover && cover.exists()),
            liked: self.own.notice_like.then(|| self.is_liked(&track.key())),
            shuffled: (self.own.notice_shuffle && !self.company.leads()).then_some(self.shuffle),
            led: self.company.leads(),
        }));
    }

    // ---- Between launches ----------------------------------------------

    /// Bring back the queue from the last time, at rest.
    pub(super) fn restore_queue(&mut self, cx: &mut Context<Self>) {
        let kept = config::load_session().queue;
        let was = Bookmark::load(&self.place);
        let place = was.as_ref().and_then(|was| was.place_in(&kept));
        // Songs of sources removed or switched off since cannot be played.
        let on = |track: &Track| self.is_on(&track.source_id);
        let place = place.filter(|&place| on(&kept[place]));
        let asked = was.as_ref().filter(|_| place.is_some()).map_or(0, |was| was.asked_in(&kept, on));
        self.at = place.map_or(0, |place| kept[..place].iter().filter(|track| on(track)).count());
        self.asked = asked;
        self.queue = kept.into_iter().filter(|track| self.is_on(&track.source_id)).map(Entry::from).collect();
        self.elapsed = was.as_ref().filter(|_| place.is_some()).map_or(0., |was| was.elapsed as f32);
        self.resume_at = (self.elapsed > 0.).then_some(self.elapsed);
        self.shuffle = was.is_some_and(|was| was.shuffle);
        self.queue_rev += 1;
        self.note_heard();
        self.saved = (self.queue_rev, self.bookmark());
        let settings = &self.settings;
        material::set_source(settings.palette, settings.color_style, settings.theme, None, cx);
        self.update_scheme(cx);
        self.publish();
    }

    /// What is kept is always one's own queue, never what somebody else plays.
    pub(super) fn bookmark(&self) -> Option<Bookmark> {
        let (queue, at) = self.own_queue();
        // The place in the song every five seconds.
        let (elapsed, asked) = self.company.kept().map_or((self.elapsed, self.asked), |own| (own.elapsed, own.asked));
        let elapsed = elapsed as u32 / 5 * 5;
        Some(Bookmark { track: queue.get(at)?.key(), at, elapsed, shuffle: self.shuffle, asked })
    }

    /// Keep the queue and the place in it, if they have changed. The place
    /// changes all the time and is a line; the queue can be the whole
    /// library, and is written only when its songs are others.
    fn save_queue(&mut self, cx: &mut Context<Self>) {
        let rev = self.company.kept().map_or(self.queue_rev, |own| own.rev);
        let now = (rev, self.bookmark());
        if now == self.saved {
            return;
        }
        if now.0 != self.saved.0 {
            let kept = config::Session { queue: self.own_queue().0.iter().map(|song| Track::clone(song)).collect(), ..Default::default() };
            // Two at once would write to one file, and the later has to win.
            static NEWEST: Mutex<u64> = Mutex::new(0);
            cx.background_executor()
                .spawn(async move {
                    let Ok(mut newest) = NEWEST.lock() else { return };
                    if rev < *newest {
                        return;
                    }
                    *newest = rev;
                    if let Err(err) = config::save_session(&kept) {
                        log::warn!("the queue was not saved: {err:#}");
                    }
                })
                .detach();
        }
        if let Some(mark) = now.1.as_ref().filter(|_| now.1 != self.saved.1)
            && let Err(err) = mark.save(&self.place)
        {
            log::warn!("the place in the queue was not saved: {err:#}");
        }
        self.saved = now;
    }
}

#[cfg(test)]
mod tests {
    use symphh_engine::config::{Levelling, Playback};
    use symphh_engine::library::{Library, Locator, Track};
    use symphh_engine::player::Audio;

    use symphh_engine::scrobble::Listening;
    use symphh_engine::sources::PlayReport;

    use super::{Duration, Instant, in_order, open_once, overlap, stands_at};
    use crate::session::along::tests::server;
    use crate::session::queue::tests::local_songs;
    use crate::session::Session;
    use crate::session::tests::with_session;

    /// A song that is 3 dB too loud, on an album that is 6.
    fn song(album: &str, number: u32) -> Track {
        serde_json::from_value(serde_json::json!({
            "source_id": "s", "locator": { "Subsonic": format!("{album}{number}") }, "title": "A", "artist": "B",
            "album": album, "album_artist": "B", "disc": 1, "number": number, "secs": 60, "added": 0, "cover": null,
            "cover_id": null, "gain_track": -3.0, "gain_album": -6.0
        }))
        .unwrap()
    }

    /// How each song of the queue is levelled when it is put on.
    fn gains(queue: &[Track], shuffle: bool, playback: &Playback) -> Vec<f32> {
        let gain = |place| playback.levelling_in(&queue[place], in_order(queue, place, shuffle)).db;
        (0..queue.len()).map(gain).collect()
    }

    #[test]
    fn an_album_is_levelled_as_one_only_where_it_is_heard_as_one() {
        let only = Playback { levelling: Levelling::Album, album_in_order_only: true, ..Playback::default() };
        let album = [song("X", 1), song("X", 2), song("X", 3)];
        assert_eq!(gains(&album, false, &only), [-6., -6., -6.]);
        assert_eq!(gains(&album, true, &only), [-3., -3., -3.], "chance picks the next");
        let mixed = [song("X", 3), song("Y", 7), song("X", 1), song("X", 2), song("Z", 3)];
        assert_eq!(gains(&mixed, false, &only), [-3., -3., -6., -6., -3.], "the last of a few goes with the one before");
        assert_eq!(gains(&[song("X", 2), song("X", 1)], false, &only), [-3., -3.], "the other way round");
        assert_eq!(gains(&album[..1], false, &only), [-3.]);
        assert!(!in_order(&album[..0], 0, false));
    }

    #[test]
    fn albums_are_levelled_as_ever_unless_it_is_asked_for() {
        let ever = Playback { levelling: Levelling::Album, ..Playback::default() };
        assert!(!ever.album_in_order_only);
        let mixed = [song("X", 3), song("Y", 7), song("X", 1)];
        assert_eq!([false, true].map(|shuffle| gains(&mixed, shuffle, &ever)), [[-6.; 3]; 2]);
        // By song it makes no difference.
        let by_song = Playback { levelling: Levelling::Track, album_in_order_only: true, ..Playback::default() };
        assert_eq!(gains(&[song("X", 1), song("X", 2)], false, &by_song), [-3., -3.]);
    }

    #[test]
    fn a_next_song_that_will_not_open_is_tried_once() {
        let gone = std::env::temp_dir().join("symphh-mobile-there-is-no-such-song.flac");
        let (mut failed, mut tries) = (false, 0);
        for _tick in 0..40 {
            let opened = open_once(&mut failed, || {
                tries += 1;
                Some((Audio::from_file(&gone), None))
            });
            assert!(opened.is_none());
        }
        assert_eq!(tries, 1);
    }

    #[test]
    fn a_song_skipped_with_a_crossfade_is_not_played_to_its_end() {
        with_session("skip-blend", |session, cx| {
            local_songs(session, 4);
            (session.settings.playback.crossfade, session.settings.playback.crossfade_on_skip) = (6., true);
            (session.playing, session.elapsed) = (true, 5.);
            session.listening = session.current().map(|song| Listening::begin(song, Duration::from_secs(5), 0));
            session.next(cx);
            assert_eq!(session.history_rev, 0, "it was heard for five seconds");
            // There is no file of the next one, which is said. That one was
            // asked for, and the one after it was not.
            assert!(session.notice.as_ref().is_some_and(|notice| notice.text.contains("“1” could not be played")));
            assert_eq!((session.at, session.playing), (1, false));
        });
    }

    /// The place the song's server would be told now.
    fn told_at(session: &Session) -> f32 {
        match session.listening.as_ref().map(Listening::started) {
            Some(PlayReport::Started { at }) => at.as_secs_f32(),
            _ => panic!("nothing is on"),
        }
    }

    #[test]
    fn a_pause_is_told_with_the_place_it_ends_at() {
        assert_eq!(stands_at(68.5, 0.5, 2., 200.), 69.5);
        assert_eq!(stands_at(199.75, 0.5, 1., 200.), 200.);
        assert_eq!(stands_at(199.75, 0.5, 1., 0.), 200.25, "nobody knows how long it is");
        with_session("pause-told", |session, cx| {
            local_songs(session, 2);
            (session.playing, session.elapsed) = (true, 10.);
            session.listening = session.current().map(|song| Listening::begin(song, Duration::from_secs(10), 0));
            session.sound_goes(false, 1., cx);
            assert_eq!((session.position(), told_at(session)), (11., 11.));
            session.sound_goes(false, 1., cx);
            assert_eq!(session.position(), 11., "it stands already");
        });
    }

    #[test]
    fn what_was_wound_past_is_not_heard_by_a_pause() {
        with_session("pause-wound", |session, cx| {
            local_songs(session, 2);
            (session.playing, session.elapsed) = (true, 28.);
            session.listening = session.current().map(|song| Listening::begin(song, Duration::ZERO, 0));
            session.heard_until(Duration::from_secs(28));
            // The player has yet to do what it was told.
            session.deck.stop();
            assert!(session.wind(false, cx));
            session.wind.as_mut().expect("it is wound").ahead = Some(33.);
            session.sound_goes(false, 1., cx);
            assert_eq!(session.position(), 33.);
            assert!(session.history().played.is_empty(), "half of its minute was not heard");
        });
    }

    #[test]
    fn a_jellyfin_server_too_hears_of_a_song_only_once_it_sounds() {
        with_session("fade-still", |session, cx| {
            session.sources.push(server("s"));
            let song = Track { locator: Locator::Jellyfin("1".into()), ..song("1", 1) };
            session.queue = vec![song.into()];
            let long_ago = Instant::now() - Duration::from_secs(60);
            session.told = long_ago;
            session.song_started(Some(Instant::now() + Duration::from_secs(60)));
            session.tick(cx);
            assert!(session.told == long_ago && session.sounds_at.is_some());
        });
    }

    #[test]
    fn a_queue_goes_on_with_no_song_of_a_source_that_is_off() {
        with_session("others-off", |session, cx| {
            local_songs(session, 1);
            session.sources.push(server("s"));
            session.library = Library::build(vec![song("1", 1), song("1", 2)]);
            session.own.goes_on = true;
            session.queue.push(song("1", 1).into());
            session.enable_source("s", false, cx);
            assert_eq!(session.queue.len(), 1);
        });
    }

    #[test]
    fn a_song_behind_a_fade_is_told_of_once_it_sounds() {
        with_session("fade-told", |session, cx| {
            let songs = ["1", "2"].map(|number| song(number, 1));
            session.sources.push(server("s"));
            session.queue = songs.map(Into::into).to_vec();
            (session.playing, session.own.fade_skip, session.own.fade_secs) = (true, true, 1.);
            session.next(cx);
            let until = session.fades_until.expect("the one before goes down");
            assert!(until <= Instant::now() + Duration::from_millis(500), "a skip fades no longer than that");

            let before = session.told;
            session.song_started(Some(Instant::now() + Duration::from_secs(60)));
            session.tick(cx);
            assert!(session.told == before && session.sounds_at.is_some(), "it is not heard yet");
            session.song_over();
            assert_eq!(session.told, before, "its server never knew of it");

            session.song_started(Some(Instant::now()));
            session.tick(cx);
            assert!(session.told > before && session.sounds_at.is_none());
        });
    }

    #[test]
    fn a_song_that_runs_out_counts_and_one_that_is_missing_is_passed_over() {
        with_session("blend", |session, cx| {
            local_songs(session, 3);
            session.playing = true;
            session.listening = session.current().map(|song| Listening::begin(song, Duration::from_secs(20), 0));
            session.blend_to(1, Err(anyhow::anyhow!("no such file")), None, 6., true, cx);
            assert_eq!(session.history_rev, 1);
            assert_eq!((session.at, session.failed), (2, 2), "one missing song does not end the music");
        });
    }

    #[test]
    fn a_song_is_heard_to_its_end_where_the_next_will_not_open() {
        assert_eq!(overlap(200., 6., false, false), 6.);
        assert_eq!(overlap(200., 6., false, true), 0., "or it ends early, with nothing to sound over its end");
        assert_eq!(overlap(200., 6., true, false), 0., "the two are joined on their album");
        assert_eq!([15., 15.5].map(|secs| overlap(secs, 6., false, false)), [0., 6.], "too short for two fades");
    }

    #[test]
    fn a_next_song_that_is_not_here_yet_is_waited_for() {
        let (mut failed, mut tries) = (false, 0);
        for _tick in 0..5 {
            open_once(&mut failed, || {
                tries += 1;
                None
            });
        }
        assert_eq!(tries, 5);
    }
}

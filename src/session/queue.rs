//! What is in the queue, and where it goes from song to song.

use std::borrow::Borrow;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::Context;
use symphh_engine::config::Repeat;
use symphh_engine::library::Track;

use super::Session;
use crate::heard::EntryId;
use crate::order;

/// A song in the queue, which can hold the same song twice.
#[derive(Clone, Debug)]
pub struct Entry {
    /// It is known by this wherever it is moved.
    pub id: EntryId,
    track: Track,
}

impl From<Track> for Entry {
    fn from(track: Track) -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self { id: LAST.fetch_add(1, Ordering::Relaxed), track }
    }
}

impl Deref for Entry {
    type Target = Track;

    fn deref(&self) -> &Track {
        &self.track
    }
}

impl DerefMut for Entry {
    fn deref_mut(&mut self) -> &mut Track {
        &mut self.track
    }
}

impl Borrow<Track> for Entry {
    fn borrow(&self) -> &Track {
        self
    }
}

fn ids(queue: &[Entry]) -> Vec<EntryId> {
    queue.iter().map(|entry| entry.id).collect()
}

impl Session {
    /// Where the queue goes from here. `on_its_own`: the song ran out.
    pub(super) fn follower(&mut self, on_its_own: bool) -> Option<usize> {
        let (len, at, asked, repeat) = (self.queue.len(), self.at, self.asked, self.repeat());
        let dice = &mut self.dice;
        let repeats = on_its_own && repeat == Repeat::One;
        if !self.shuffle || len < 2 || repeats || order::asked_first(at, asked, len).is_some() {
            return order::follows(len, at, asked, self.shuffle, repeat, on_its_own, |below| dice.below(below));
        }
        let goes_round = repeat == Repeat::All || !on_its_own;
        self.heard.next(&ids(&self.queue), at, self.own.shuffle_once, goes_round, |below| dice.below(below))
    }

    /// Where Previous goes, `elapsed` seconds into the song. With shuffle on
    /// that is to the song that was on before, and this one starts over where
    /// there was none.
    pub(super) fn goes_back(&mut self, elapsed: u32) -> usize {
        let at = order::before(self.queue.len(), self.at, elapsed);
        let Some(on) = self.current_id().filter(|_| self.shuffle && at != self.at) else { return at };
        self.heard.back(on, &ids(&self.queue)).unwrap_or(self.at)
    }

    fn current_id(&self) -> Option<EntryId> {
        self.queue.get(self.at).map(|entry| entry.id)
    }

    /// The song that is on from now counts as heard by shuffle. Not one of
    /// somebody else's: the queue that it stands in is not one's own.
    pub(super) fn note_heard(&mut self) {
        if let Some(on) = self.current_id().filter(|_| !self.company.leads()) {
            self.heard.note(on, &ids(&self.queue));
        }
    }

    /// Shuffle was switched: what was heard before counts no more.
    pub(super) fn heard_anew(&mut self) {
        self.heard.anew(self.current_id());
    }

    /// Have shuffle play each song once, or by chance alone.
    pub fn shuffle_once(&mut self, on: bool, cx: &mut Context<Self>) {
        self.change_own(|own| own.shuffle_once = on, cx);
        self.plan_next(cx);
    }

    // ---- Arranging it --------------------------------------------------

    /// Take a song out of the queue. The playing one stays.
    pub fn remove_queued(&mut self, place: usize, cx: &mut Context<Self>) {
        if self.company.leads() || place >= self.queue.len() || place == self.at || !self.may_change(cx) {
            return;
        }
        self.queue.remove(place);
        (self.at, self.asked) = order::removed(self.at, self.asked, place);
        self.queue_changed(cx);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use symphh_engine::config::{Repeat, SourceConfig, SourceKind};
    use symphh_engine::library::Track;

    use super::{Entry, Session};
    use crate::session::along::tests::{sam_paused, server};
    use crate::session::tests::with_session;

    fn song(name: impl ToString) -> Entry {
        let name = name.to_string();
        let track: Track = serde_json::from_value(serde_json::json!({
            "source_id": "files", "locator": { "File": format!("/there/is/no/{name}.mp3") }, "title": name, "artist": "B",
            "album": "C", "album_artist": "B", "disc": 1, "number": 0, "secs": 60, "added": 0, "cover": null, "cover_id": null
        }))
        .unwrap();
        track.into()
    }

    /// A queue of so many songs, called by their places, the first of them on.
    /// None can be opened: what is asked for by hand is on all the same.
    pub fn local_songs(session: &mut Session, many: usize) {
        session.sources.push(SourceConfig::new("files".into(), SourceKind::Local { path: "/there/is/no".into() }));
        session.queue = (0..many).map(song).collect();
        session.queue_rev += 1;
    }

    fn on(session: &Session) -> String {
        session.current().map(|song| song.title.clone()).unwrap_or_default()
    }

    #[test]
    fn shuffle_plays_each_song_once_and_previous_goes_back() {
        with_session("queue-once", |session, cx| {
            local_songs(session, 12);
            session.toggle_shuffle(cx);
            session.shuffle_once(true, cx);
            let mut way = vec![on(session)];
            for n in 0..8 {
                session.next(cx);
                way.push(on(session));
                // Places change, and songs do not.
                session.move_queued(n, 11 - n, cx);
            }
            for back in [7, 6, 5] {
                session.previous(cx);
                assert_eq!(on(session), way[back]);
            }
            // Somebody else's songs are no part of it.
            let heard = session.heard.clone();
            let sam = sam_paused();
            session.sources.push(server("home"));
            session.listen_along(sam, cx);
            session.previous(cx);
            session.next(cx);
            session.leave_along(cx);
            assert_eq!(session.heard, heard);
            for again in [6, 7, 8] {
                session.next(cx);
                assert_eq!(on(session), way[again]);
            }
            for _ in 0..3 {
                session.next(cx);
                way.push(on(session));
            }
            way.sort();
            way.dedup();
            assert_eq!(way.len(), 12, "each once");
            // The song ran out, and the music ends with it unless it repeats.
            assert_eq!(session.follower(true), None);
            session.settings.playback.repeat = Repeat::All;
            assert!(session.follower(true).is_some_and(|next| next != session.at));
            session.settings.playback.repeat = Repeat::One;
            assert_eq!(session.follower(true), Some(session.at));
        });
    }

    #[test]
    fn a_song_asked_for_comes_before_any_that_shuffle_picks() {
        with_session("queue-asked", |session, cx| {
            local_songs(session, 20);
            session.toggle_shuffle(cx);
            session.shuffle_once(true, cx);
            session.play_queued_next(9, cx);
            assert_eq!(session.follower(true), Some(1));
            session.next(cx);
            assert_eq!(on(session), "9");
            session.previous(cx);
            assert_eq!(on(session), "0");
        });
    }

    /// A long queue is planned anew with every song and every change.
    #[test]
    fn a_queue_of_thousands_is_no_trouble() {
        with_session("queue-long", |session, cx| {
            local_songs(session, 50_000);
            session.toggle_shuffle(cx);
            session.shuffle_once(true, cx);
            let since = std::time::Instant::now();
            (0..20).for_each(|_| session.next(cx));
            assert_eq!(session.queue.len(), 50_000);
            assert!(since.elapsed() < Duration::from_secs(4), "{:?}", since.elapsed());
        });
    }
}

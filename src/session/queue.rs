//! What is in the queue, and arranging it: what is taken out can be put back.

use std::borrow::Borrow;
use std::collections::HashSet;
use std::ops::{Deref, DerefMut, Range};
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::Context;
use symphh_engine::config::Repeat;
use symphh_engine::library::{Track, TrackKey};
use symphh_engine::words::plural;

use super::playlists::Undo;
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

/// Songs in a row that were taken out of the queue.
#[derive(Clone, Debug)]
pub struct Taken {
    songs: Vec<Entry>,
    /// Where the first of them was, and which song was before it.
    place: usize,
    after: Option<EntryId>,
    /// How many of them, the first ones, were asked for with Play next.
    asked: usize,
    /// What the queue went on with in their place, where it does so at its end.
    instead: Vec<EntryId>,
}

/// Where the playing song is, how many behind it were asked for, and the one
/// lined up to follow it.
type Places = (usize, usize, Option<usize>);

impl Taken {
    fn out_of(queue: &mut Vec<Entry>, places: Range<usize>, at: usize, asked: usize) -> Self {
        Self {
            place: places.start,
            after: places.start.checked_sub(1).map(|before| queue[before].id),
            asked: places.clone().filter(|place| *place > at && *place <= at + asked).count(),
            songs: queue.drain(places).collect(),
            instead: Vec::new(),
        }
    }

    fn keep_only(&mut self, stays: impl Fn(&Entry) -> bool) {
        self.asked = self.songs.iter().take(self.asked).filter(|song| stays(song)).count();
        self.songs.retain(stays);
    }

    /// Put them back behind the song they were behind, whatever has changed
    /// since. Gives back where the others are then.
    fn put_back(self, queue: &mut Vec<Entry>, (mut at, mut asked, mut lined_up): Places) -> Places {
        // Those that came in their place go, but for what is on or was asked for.
        let stay: Vec<EntryId> = queue.iter().skip(at).take(asked + 1).map(|entry| entry.id).collect();
        let goes = |entry: &Entry| self.instead.contains(&entry.id) && !stay.contains(&entry.id);
        if let Some(now) = order::thinned(queue, at, asked, lined_up, goes) {
            (at, asked, lined_up) = (now.at, now.asked, now.lined_up);
        }
        let many = self.songs.len();
        let before = self.after.and_then(|after| queue.iter().position(|entry| entry.id == after));
        let mut place = before.map_or(self.place.min(queue.len()), |before| before + 1);
        // Songs asked for since stay together.
        if place > at && place <= at + asked && self.asked < many {
            place = at + asked + 1;
        }
        // And what is lined up is heard next in any case.
        if lined_up == Some(place) {
            place += 1;
        }
        let moved = |other: usize| if other >= place { other + many } else { other };
        let now = if queue.is_empty() { 0 } else { moved(at) };
        // A song lined up right behind it is one of the first ones.
        let first_ones = asked.max(usize::from(lined_up == Some(at + 1)));
        let joins = self.asked > 0 && place > at && place <= at + first_ones + 1;
        queue.splice(place..place, self.songs);
        (now, if joins { first_ones + self.asked } else { asked }, lined_up.map(moved))
    }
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
        let said = format!("“{}” was removed", self.queue[place].title);
        let taken = Taken::out_of(&mut self.queue, place..place + 1, self.at, self.asked);
        (self.at, self.asked) = order::removed(self.at, self.asked, place);
        self.say_taken(said, taken, cx);
    }

    /// How many songs are behind the playing one.
    pub fn follow_it(&self) -> usize {
        self.queue.len().saturating_sub(self.at + 1)
    }

    /// Take out all that is behind the playing song, which goes on.
    pub fn clear_rest(&mut self, cx: &mut Context<Self>) {
        let many = self.follow_it();
        if self.company.leads() || many == 0 || !self.may_change(cx) {
            return;
        }
        let taken = Taken::out_of(&mut self.queue, self.at + 1..self.at + 1 + many, self.at, self.asked);
        self.asked = 0;
        let were = if many == 1 { "was" } else { "were" };
        self.say_taken(format!("{} {were} removed", plural(many, "song")), taken, cx);
    }

    fn say_taken(&mut self, said: String, mut taken: Taken, cx: &mut Context<Self>) {
        self.say(said, cx);
        let left = self.queue.len();
        self.queue_changed(cx);
        taken.instead = ids(&self.queue[left..]);
        if let Some(notice) = &mut self.notice {
            notice.undo = Some(Undo::Songs(taken));
        }
    }

    /// Put songs back that were taken out: into one's own queue, also while
    /// somebody else chooses the songs.
    pub(super) fn put_back(&mut self, mut taken: Taken, cx: &mut Context<Self>) {
        // Their source may have been switched off since.
        let on = |song: &Entry| self.is_on(&song.source_id);
        taken.keep_only(on);
        if let Some(own) = self.company.kept_mut() {
            (own.at, own.asked, _) = taken.put_back(&mut own.queue, (own.at, own.asked, None));
            self.queue_rev += 1;
            own.rev = self.queue_rev;
            cx.notify();
            return;
        }
        // What cannot be taken back is heard first.
        self.unline();
        let places = (self.at, self.asked, self.lined_up_at());
        (self.at, self.asked, self.next_up) = taken.put_back(&mut self.queue, places);
        self.queue_changed(cx);
    }

    /// Take the songs of a library that is left out now from one's own queue,
    /// and from what Undo would put back. The one that is on plays to its end,
    /// and one that is lined up is heard.
    pub(super) fn drop_left_out(&mut self, gone: &HashSet<TrackKey>, cx: &mut Context<Self>) {
        let (own, at) = self.own_queue();
        let lined_up = self.lined_up_at().filter(|_| !self.company.leads());
        let heard = [Some(at), lined_up].into_iter().flatten().filter_map(|place| own.get(place));
        let heard: Vec<_> = heard.map(|song| (song.id, song.key())).filter(|(_, key)| gone.contains(key)).collect();
        self.leaves.extend(heard);
        if let Some(Undo::Songs(taken)) = self.notice.as_mut().and_then(|notice| notice.undo.as_mut()) {
            taken.keep_only(|song| !gone.contains(&song.key()));
        }
        let goes = |song: &Entry, on: Option<EntryId>| Some(song.id) != on && gone.contains(&song.key());
        if let Some(own) = self.company.kept_mut() {
            let on = own.queue.get(own.at).map(|song| song.id);
            if let Some(now) = order::thinned(&mut own.queue, own.at, own.asked, None, |song| goes(song, on)) {
                (own.at, own.asked) = (now.at, now.asked);
                self.queue_rev += 1;
                own.rev = self.queue_rev;
            }
            return;
        }
        let (on, lined_up) = (self.current_id(), self.lined_up_at());
        if let Some(now) = order::thinned(&mut self.queue, self.at, self.asked, lined_up, |song| goes(song, on)) {
            (self.at, self.asked, self.next_up) = (now.at, now.asked, now.lined_up);
            self.queue_changed(cx);
        }
    }

    /// Songs of a source that are there, whichever of its libraries are shown.
    pub(super) fn stay_queued(&mut self, there: &HashSet<TrackKey>) {
        self.leaves.retain(|(_, song)| !there.contains(song));
    }

    /// Another song is on than one that was only to play to its end.
    pub(super) fn take_out_left(&mut self) {
        // While somebody else chooses, it is in one's own queue.
        if self.company.leads() {
            return;
        }
        let on = self.current_id();
        for (id, key) in std::mem::take(&mut self.leaves) {
            if Some(id) == on {
                self.leaves.push((id, key));
            } else if let Some(place) = self.queue.iter().position(|song| song.id == id) {
                self.queue.remove(place);
                (self.at, self.asked) = order::removed(self.at, self.asked, place);
                self.queue_rev += 1;
            }
        }
    }

    /// The queue is another one now: what was taken out of the one before is
    /// not to come back into it.
    pub(super) fn forget_taken(&mut self, cx: &mut Context<Self>) {
        if self.notice.as_ref().is_some_and(|notice| matches!(notice.undo, Some(Undo::Songs(_)))) {
            self.dismiss_notice(cx);
        }
    }

    /// Make a playlist of one's own queue, in its order.
    pub fn save_queue_as(&mut self, name: &str, cx: &mut Context<Self>) {
        let songs: Vec<TrackKey> = self.own_queue().0.iter().map(|song| song.key()).collect();
        self.new_playlist(name, &songs, cx);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use symphh_engine::config::{Repeat, SourceConfig, SourceKind};
    use symphh_engine::library::{Library, Track};

    use super::{Entry, Session, Taken, ids};
    use crate::session::along::tests::{along_with_sam, sam_paused, server};
    use crate::session::RowSwipe;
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

    fn titles(queue: &[Entry]) -> Vec<&str> {
        queue.iter().map(|song| song.title.as_str()).collect()
    }

    fn on(session: &Session) -> String {
        session.current().map(|song| song.title.clone()).unwrap_or_default()
    }

    #[test]
    fn what_is_taken_out_comes_back_as_it_was() {
        const LEN: usize = 6;
        let all: Vec<Entry> = (0..LEN).map(song).collect();
        for at in 0..LEN {
            for asked in 0..LEN - at {
                let lists = (0..LEN).filter(|place| *place != at).map(|place| place..place + 1);
                for places in lists.chain(std::iter::once(at + 1..LEN)) {
                    let mut queue = all.clone();
                    let taken = Taken::out_of(&mut queue, places.clone(), at, asked);
                    assert_eq!(queue.len(), LEN - places.len());
                    let gone = places.clone().filter(|place| *place > at && *place <= at + asked).count();
                    let now = at - if places.start < at { 1 } else { 0 };
                    let back = taken.put_back(&mut queue, (now, asked - gone, None));
                    assert_eq!((ids(&queue), back), (ids(&all), (at, asked, None)), "{places:?} of {asked} behind {at}");
                }
            }
        }
    }

    #[test]
    fn what_is_taken_out_comes_back_into_a_queue_that_has_changed() {
        let all: Vec<Entry> = (0..6).map(song).collect();
        let without = |places: std::ops::Range<usize>, at, asked| {
            let mut queue = all.clone();
            let taken = Taken::out_of(&mut queue, places, at, asked);
            (queue, taken)
        };
        // Two songs were asked for since. They are heard first.
        let (mut queue, taken) = without(2..6, 1, 1);
        queue.extend([song("x"), song("y")]);
        assert_eq!(taken.put_back(&mut queue, (1, 2, None)), (1, 3, None));
        assert_eq!(titles(&queue), ["0", "1", "x", "y", "2", "3", "4", "5"]);
        // One that is lined up is heard next, wherever it is.
        let (mut queue, taken) = without(2..6, 1, 0);
        queue.push(song("x"));
        assert_eq!(taken.put_back(&mut queue, (1, 0, Some(2))), (1, 0, Some(2)));
        assert_eq!(titles(&queue), ["0", "1", "x", "2", "3", "4", "5"]);
        let (mut queue, taken) = without(2..3, 1, 0);
        assert_eq!(taken.put_back(&mut queue, (1, 0, Some(4))), (1, 0, Some(5)));
        // So it is one of those that are heard first, in front of those that
        // come back and were asked for.
        let (mut queue, taken) = without(2..3, 1, 1);
        assert_eq!(taken.put_back(&mut queue, (1, 0, Some(2))), (1, 2, Some(2)));
        assert_eq!(titles(&queue), ["0", "1", "3", "2", "4", "5"]);
        // Two were asked for, and the second comes back once others were on in
        // between. The first was let go by then, and is not counted for it.
        let (mut queue, taken) = without(3..4, 1, 2);
        assert_eq!(taken.put_back(&mut queue, (1, 0, None)), (1, 0, None));
        assert_eq!(ids(&queue), ids(&all));
        // The song that was before it is gone, or there is none at all.
        let (mut queue, taken) = without(4..5, 1, 0);
        queue.remove(3);
        assert_eq!(taken.clone().put_back(&mut queue, (1, 0, None)), (1, 0, None));
        assert_eq!(titles(&queue), ["0", "1", "2", "5", "4"]);
        assert_eq!(taken.put_back(&mut Vec::new(), (0, 0, None)), (0, 0, None));
    }

    #[test]
    fn what_follows_is_cleared_and_comes_back_after_the_song_changed() {
        with_session("queue-clear", |session, cx| {
            local_songs(session, 6);
            (session.at, session.asked) = (2, 2);
            session.plan_next(cx);
            session.clear_rest(cx);
            assert_eq!((titles(&session.queue), session.at, session.asked), (vec!["0", "1", "2"], 2, 0));
            assert_eq!((session.next_up, session.follow_it()), (None, 0));
            assert!(session.notice.as_ref().is_some_and(|notice| notice.text == "3 songs were removed"));
            session.undo(cx);
            assert_eq!((titles(&session.queue), session.at, session.asked), (vec!["0", "1", "2", "3", "4", "5"], 2, 2));
            assert!(session.notice.is_none() && session.next_up == Some(3));

            session.clear_rest(cx);
            session.at = 0;
            session.undo(cx);
            assert_eq!((titles(&session.queue), on(session)), (vec!["0", "1", "2", "3", "4", "5"], "0".into()));
        });
    }

    #[test]
    fn a_song_taken_out_comes_back_where_it_was() {
        with_session("queue-remove", |session, cx| {
            local_songs(session, 4);
            session.at = 2;
            session.remove_queued(0, cx);
            session.remove_queued(1, cx);
            assert_eq!((titles(&session.queue), session.at), (vec!["1", "2", "3"], 1), "the one that is on stays");
            session.undo(cx);
            assert_eq!((titles(&session.queue), session.at), (vec!["0", "1", "2", "3"], 2));
            session.undo(cx);
            assert_eq!(session.queue.len(), 4, "once");
        });
    }

    /// With the setting that has a queue go on, others come at once.
    #[test]
    fn what_came_in_place_of_cleared_songs_goes_when_they_come_back() {
        with_session("queue-goes-on", |session, cx| {
            local_songs(session, 4);
            session.own.goes_on = true;
            session.library = Library::build((0..3).map(|n| Track::clone(&song(format!("other {n}")))).collect());
            session.at = 1;
            session.clear_rest(cx);
            assert_eq!(session.queue.len(), 5);
            session.undo(cx);
            assert_eq!((titles(&session.queue), session.at, session.next_up), (vec!["0", "1", "2", "3"], 1, Some(2)));
            // One that was asked for meanwhile stays, and so does one that is on.
            session.clear_rest(cx);
            session.play_queued_next(3, cx);
            let asked = session.queue[2].title.clone();
            session.undo(cx);
            assert_eq!((titles(&session.queue), session.asked), (vec!["0", "1", &asked, "2", "3"], 1));
            session.clear_rest(cx);
            session.at = 2;
            let now = on(session);
            session.undo(cx);
            assert_eq!((titles(&session.queue)[..6].to_vec(), on(session)), (vec!["0", "1", &asked, "2", "3", &now], now.clone()));
        });
    }

    #[test]
    fn what_is_about_to_start_cannot_be_cleared_away() {
        with_session("queue-lined-up", |session, cx| {
            local_songs(session, 4);
            (session.next_up, session.lined_up) = (Some(1), Some(None));
            session.clear_rest(cx);
            assert_eq!((session.queue.len(), session.next_up), (4, Some(1)));
            assert!(session.notice.as_ref().is_some_and(|notice| notice.undo.is_none()), "it is said why");
        });
    }

    #[test]
    fn nothing_comes_back_into_another_queue() {
        with_session("queue-other", |session, cx| {
            local_songs(session, 4);
            session.library = Library::build(vec![Track::clone(&song("new"))]);
            session.clear_rest(cx);
            session.play(vec![0], 0, cx);
            session.undo(cx);
            assert_eq!(titles(&session.queue), ["new"]);
        });
    }

    #[test]
    fn a_queue_is_saved_in_its_order_with_each_song_once() {
        with_session("queue-save", |session, cx| {
            local_songs(session, 3);
            let mut other = song("2");
            other.source_id = "other".into();
            session.queue.insert(1, other);
            session.queue.push(song("0"));
            session.at = 2;
            session.save_queue_as(" Evening ", cx);
            let list = session.collections.playlists.last().expect("it was made");
            let wanted: Vec<_> = session.queue[..4].iter().map(|song| song.key()).collect();
            assert_eq!((list.name.as_str(), &list.tracks), ("Evening", &wanted));
        });
    }

    #[test]
    fn songs_move_past_the_one_that_is_on() {
        with_session("queue-move", |session, cx| {
            local_songs(session, 5);
            session.at = 2;
            session.move_queued(0, 4, cx);
            assert_eq!((titles(&session.queue), on(session)), (vec!["1", "2", "3", "4", "0"], "2".into()));
            session.move_queued(3, 0, cx);
            assert_eq!((titles(&session.queue), on(session)), (vec!["4", "1", "2", "3", "0"], "2".into()));
        });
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
            session.remove_queued((session.at + 1) % 12, cx);
            session.undo(cx);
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
            session.clear_rest(cx);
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

    #[test]
    fn a_song_swiped_in_a_list_does_what_is_set_and_says_so() {
        with_session("queue-swiped", |session, cx| {
            let said = |session: &Session| session.notice.as_ref().map(|notice| notice.text.to_string()).unwrap_or_default();
            local_songs(session, 2);
            session.library = Library::build(vec![Track::clone(&song("x")), Track::clone(&song("y"))]);
            let [x, y] = ["x", "y"].map(|name| song(name).key());
            session.swiped(&x, RowSwipe::Queue, cx);
            assert_eq!((titles(&session.queue), said(session)), (vec!["0", "1", "x"], "Added to the queue".into()));
            session.swiped(&y, RowSwipe::PlayNext, cx);
            assert_eq!((titles(&session.queue), said(session)), (vec!["0", "y", "1", "x"], "Plays next".into()));
            for (likes, says) in [(true, "Liked"), (false, "No longer liked")] {
                session.swiped(&x, RowSwipe::Like, cx);
                assert_eq!((session.is_liked(&x), said(session)), (likes, says.into()));
            }
            session.swiped(&x, RowSwipe::Nothing, cx);
            assert_eq!(session.queue.len(), 4);
            // While somebody else chooses the songs it is for afterwards.
            session.sources.push(server("home"));
            session.listen_along(sam_paused(), cx);
            session.swiped(&x, RowSwipe::PlayNext, cx);
            assert!(said(session).starts_with("Added to your own queue"));
            session.leave_along(cx);
            assert_eq!(titles(&session.queue), ["0", "x", "y", "1", "x"]);
        });
    }

    #[test]
    fn a_heard_song_asked_for_at_the_end_is_the_last_one() {
        with_session("queue-asked-last", |session, cx| {
            local_songs(session, 6);
            session.toggle_shuffle(cx);
            session.shuffle_once(true, cx);
            (0..5).for_each(|_| session.next(cx));
            assert_eq!(session.follower(true), None, "all were on");
            let place = (session.at + 2) % 6;
            let asked = session.queue[place].title.clone();
            session.play_queued_next(place, cx);
            session.next(cx);
            assert_eq!((on(session), session.follower(true)), (asked, None));
        });
    }

    #[test]
    fn what_was_taken_out_comes_back_into_ones_own_queue_while_they_choose() {
        with_session("queue-along-undo", |session, cx| {
            along_with_sam(session, cx);
            session.leave_along(cx);
            session.clear_rest(cx);
            assert_eq!(titles(&session.queue), ["a", "b"]);
            let sam = sam_paused();
            session.listen_along(sam, cx);
            session.undo(cx);
            assert_eq!((titles(&session.queue), session.asked), (vec!["s1"], 0), "theirs is as it was");
            session.leave_along(cx);
            assert_eq!((titles(&session.queue), session.at, session.asked), (vec!["a", "b", "c", "d"], 1, 1));
            assert_eq!(session.position(), 42.);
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
            session.clear_rest(cx);
            session.undo(cx);
            assert_eq!(session.queue.len(), 50_000);
            assert!(since.elapsed() < Duration::from_secs(4), "{:?}", since.elapsed());
        });
    }
}

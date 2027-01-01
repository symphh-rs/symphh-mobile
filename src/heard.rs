//! What was on, for shuffle: so that it can play each song once, and Previous
//! goes back the way the music came. Songs are known by the numbers of their
//! entries in the queue, since their places move. Plain rules like those in
//! `order`, and the desktop app's too.

use std::collections::HashSet;

/// The number of an entry in the queue. No two have the same.
pub type EntryId = u64;

/// How far back Previous goes at most.
const LONGEST_WAY: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// The songs in the order they were put on.
    way: Vec<EntryId>,
    /// How many at its end lie ahead again, since Previous went back past them.
    ahead: usize,
    /// Those that are not picked again before the others were.
    round: HashSet<EntryId>,
    /// A song that Play next brings on. It has its turn and begins no round.
    asked: Option<EntryId>,
}

impl Heard {
    /// Shuffle is switched on while `on` is on. All others are yet to come.
    pub fn anew(&mut self, on: Option<EntryId>) {
        self.way.truncate(self.way.len() - self.ahead);
        self.ahead = 0;
        self.way.extend(on.filter(|on| self.way.last() != Some(on)));
        self.round = on.into_iter().collect();
    }

    /// This one was asked for with Play next, and is about to be on.
    pub fn asked_for(&mut self, song: EntryId) {
        self.asked = Some(song);
    }

    /// The music has ended: what comes after that is from all songs again.
    pub fn round_over(&mut self) {
        self.round.clear();
    }

    /// How much of the way lies behind, with the song that is on.
    fn behind(&self) -> usize {
        self.way.len() - self.ahead
    }

    /// Go back to the song that was on before `on`, of those that are still
    /// in the `queue`. Gives back its place.
    pub fn back(&mut self, on: EntryId, queue: &[EntryId]) -> Option<usize> {
        let mut before = self.way[..self.behind()].iter().enumerate().rev().filter(|(_, song)| **song != on);
        let (at, place) = before.find_map(|(at, song)| Some((at, place_of(*song, queue)?)))?;
        self.ahead = self.way.len() - at - 1;
        Some(place)
    }

    /// Where the way goes on from `on`, if Previous has gone back on it: how
    /// far along that is, and the song's place in the queue.
    fn forward(&self, on: EntryId, queue: &[EntryId]) -> Option<(usize, usize)> {
        let mut after = self.way.iter().enumerate().skip(self.behind()).filter(|(_, song)| **song != on);
        after.find_map(|(at, song)| Some((at, place_of(*song, queue)?)))
    }

    /// The place of the song to follow the one at `at`. First along the way,
    /// then by chance: any other song, or with `once` only one that has yet to
    /// be on. When all have been, it `goes_round` or ends. `random` gives a
    /// number below the one it gets.
    pub fn next(
        &self,
        queue: &[EntryId],
        at: usize,
        once: bool,
        goes_round: bool,
        random: impl FnOnce(usize) -> usize,
    ) -> Option<usize> {
        if let Some((_, place)) = self.forward(*queue.get(at)?, queue) {
            return Some(place);
        }
        let others = (0..queue.len()).filter(|place| *place != at);
        let mut left: Vec<usize> = others.clone().filter(|place| !once || !self.round.contains(&queue[*place])).collect();
        if left.is_empty() && goes_round {
            left = others.collect();
        }
        if left.is_empty() { None } else { Some(left[random(left.len())]) }
    }

    /// This song of the queue is on from now. Not before: the next one is
    /// chosen early, and another may be on by then.
    pub fn note(&mut self, song: EntryId, queue: &[EntryId]) {
        let asked = self.asked.take() == Some(song);
        let on = self.behind().checked_sub(1).map(|at| self.way[at]);
        if on != Some(song) {
            let along = on.and_then(|on| self.forward(on, queue)).filter(|(at, _)| self.way[*at] == song);
            if let Some((at, _)) = along {
                self.ahead = self.way.len() - at - 1;
            } else {
                if !asked && queue.iter().all(|other| self.round.contains(other)) {
                    self.round.clear();
                }
                self.way.truncate(self.behind());
                self.ahead = 0;
                self.way.push(song);
                self.way.drain(..self.way.len().saturating_sub(LONGEST_WAY));
            }
        }
        self.round.insert(song);
    }
}

fn place_of(song: EntryId, queue: &[EntryId]) -> Option<usize> {
    queue.iter().position(|other| *other == song)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{EntryId, Heard, LONGEST_WAY};
    use crate::order::Dice;

    /// A queue that is played with shuffle on.
    struct Plays {
        queue: Vec<EntryId>,
        at: usize,
        once: bool,
        round: bool,
        heard: Heard,
        dice: Dice,
    }

    impl Plays {
        fn of(songs: EntryId, once: bool) -> Self {
            let queue: Vec<EntryId> = (0..songs).collect();
            let mut heard = Heard::default();
            heard.note(0, &queue);
            Self { queue, at: 0, once, round: false, heard, dice: Dice::seeded(7) }
        }

        fn put_on(&mut self, at: usize) -> EntryId {
            self.at = at;
            self.heard.note(self.queue[at], &self.queue);
            self.queue[at]
        }

        fn next(&mut self) -> Option<EntryId> {
            let dice = &mut self.dice;
            let to = self.heard.next(&self.queue, self.at, self.once, self.round, |below| dice.below(below))?;
            Some(self.put_on(to))
        }

        fn previous(&mut self) -> Option<EntryId> {
            let to = self.heard.back(self.queue[self.at], &self.queue)?;
            Some(self.put_on(to))
        }

        fn rest(&mut self) -> Vec<EntryId> {
            std::iter::from_fn(|| self.next()).take(1000).collect()
        }
    }

    fn sorted(mut songs: Vec<EntryId>) -> Vec<EntryId> {
        songs.sort();
        songs
    }

    #[test]
    fn a_hundred_songs_are_each_heard_once() {
        let mut plays = Plays::of(100, true);
        let heard = plays.rest();
        assert_ne!(heard, (1..100).collect::<Vec<_>>(), "not in their order");
        assert_eq!(sorted(heard), (1..100).collect::<Vec<_>>());
    }

    #[test]
    fn repeating_all_the_next_round_has_them_all_again() {
        let mut plays = Plays { round: true, ..Plays::of(20, true) };
        let heard: Vec<EntryId> = std::iter::once(0).chain((0..199).map(|_| plays.next().expect("it goes on"))).collect();
        for round in heard.chunks(20) {
            assert_eq!(sorted(round.to_vec()), (0..20).collect::<Vec<_>>());
        }
        assert!(heard.windows(2).all(|two| two[0] != two[1]), "nor one twice where two rounds meet");
    }

    #[test]
    fn without_the_setting_it_is_by_chance_and_has_no_end() {
        let mut plays = Plays::of(5, false);
        let heard: Vec<EntryId> = (0..200).map(|_| plays.next().expect("it goes on")).collect();
        assert!(heard.windows(2).all(|two| two[0] != two[1]));
        assert_eq!(heard.iter().collect::<HashSet<_>>().len(), 5);
    }

    #[test]
    fn songs_put_in_taken_out_and_moved_in_the_middle_of_it() {
        let mut plays = Plays::of(30, true);
        let mut heard: Vec<EntryId> = (0..10).map(|_| plays.next().unwrap()).collect();
        // The playing song is followed, as `order` does it.
        let on = plays.queue[plays.at];
        plays.queue.reverse();
        plays.queue.extend([100, 101]);
        let gone = *plays.queue.iter().find(|song| **song != 0 && !heard.contains(song)).unwrap();
        plays.queue.retain(|song| *song != gone);
        plays.at = plays.queue.iter().position(|song| *song == on).unwrap();
        heard.extend(plays.rest());
        let wanted: Vec<EntryId> = (1..30).filter(|song| *song != gone).chain([100, 101]).collect();
        assert_eq!(sorted(heard), wanted);
    }

    #[test]
    fn previous_goes_back_the_way_and_next_along_it_again() {
        for once in [false, true] {
            let mut plays = Plays::of(50, once);
            let way: Vec<EntryId> = std::iter::once(0).chain((0..6).map(|_| plays.next().unwrap())).collect();
            let back: Vec<EntryId> = (0..3).map(|_| plays.previous().unwrap()).collect();
            assert_eq!(back, [way[5], way[4], way[3]]);
            let again: Vec<EntryId> = (0..3).map(|_| plays.next().unwrap()).collect();
            assert_eq!(again, way[4..]);
            let new = plays.next().unwrap();
            assert!(!once || !way.contains(&new), "and then to a new one");
            // Back at the first there is none before it.
            while plays.previous().is_some() {}
            assert_eq!(plays.queue[plays.at], 0);
        }
    }

    #[test]
    fn a_song_put_on_by_hand_is_where_the_way_goes_on() {
        let mut plays = Plays::of(50, true);
        let way: Vec<EntryId> = (0..4).map(|_| plays.next().unwrap()).collect();
        plays.previous();
        plays.previous();
        let tapped = (1..50).find(|song| !way.contains(song)).unwrap();
        plays.put_on(tapped as usize);
        assert_eq!(plays.previous(), Some(way[1]));
        assert_eq!(plays.next(), Some(tapped), "the one left behind is no longer ahead");
        // One that is gone from the queue is passed over.
        plays.queue.retain(|song| *song != way[1]);
        plays.at = plays.queue.iter().position(|song| *song == tapped).unwrap();
        assert_eq!(plays.previous(), Some(way[0]));
    }

    #[test]
    fn a_song_again_counts_once() {
        let mut plays = Plays::of(3, true);
        plays.next();
        // It repeats, or Previous has it start over.
        (0..3).for_each(|_| _ = plays.put_on(plays.at));
        assert_eq!(plays.previous(), Some(0));
        assert_eq!(plays.rest().len(), 2);
    }

    #[test]
    fn switched_off_and_on_again_all_are_yet_to_come() {
        let mut plays = Plays::of(10, true);
        let before = (0..5).map(|_| plays.next().unwrap()).last().unwrap();
        plays.previous();
        let on = plays.queue[plays.at];
        plays.heard.anew(Some(on));
        let rest = plays.rest();
        assert_eq!(sorted(rest.clone()), (0..10).filter(|song| *song != on).collect::<Vec<_>>());
        assert!(rest.contains(&before));
    }

    #[test]
    fn after_the_end_a_song_put_on_begins_anew() {
        let mut plays = Plays::of(10, true);
        plays.rest();
        // Any of them is tapped, or Play is pressed on the last.
        let mut tapped = Plays { heard: plays.heard.clone(), queue: plays.queue.clone(), ..Plays::of(10, true) };
        tapped.put_on((plays.at + 1) % 10);
        assert_eq!(tapped.rest().len(), 9);
        plays.heard.round_over();
        plays.put_on(plays.at);
        assert_eq!(plays.rest().len(), 9);
    }

    #[test]
    fn a_song_asked_for_at_the_end_of_a_round_begins_no_other() {
        for asked in [vec![3], vec![3, 5]] {
            let mut plays = Plays::of(10, true);
            plays.rest();
            for song in asked {
                plays.heard.asked_for(song);
                plays.put_on(song as usize);
            }
            assert!(plays.rest().is_empty(), "all were on, and the music ends");
            // It goes round where that is set, with all of them again.
            plays.round = true;
            let round: Vec<EntryId> = (0..10).map(|_| plays.next().unwrap()).collect();
            assert_eq!(sorted(round), (0..10).collect::<Vec<_>>());
        }
        // Another is tapped before its turn: that begins anew.
        let mut plays = Plays::of(10, true);
        plays.rest();
        plays.heard.asked_for(3);
        plays.put_on((plays.at + 1) % 10);
        assert_eq!(plays.rest().len(), 9);
    }

    #[test]
    fn the_way_is_not_endless() {
        let mut plays = Plays::of(5, false);
        (0..LONGEST_WAY + 50).for_each(|_| _ = plays.next());
        assert_eq!(plays.heard.way.len(), LONGEST_WAY);
        assert!(plays.previous().is_some());
    }
}

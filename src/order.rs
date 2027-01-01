//! What plays after what. Plain rules over places in a queue, with nothing in
//! them of the sound or the screen, so that they can be tested as they are.
//! They are the desktop app's rules.

use symphh_engine::config::Repeat;

/// Where a queue goes from the song at `at`, with so many songs `asked` for
/// right behind it. `on_its_own` is for a song that ran out; a skip by hand
/// ignores repeating one song, and goes round at the end. `random` gives a
/// number below the one it gets.
pub fn follows(
    len: usize,
    at: usize,
    asked: usize,
    shuffle: bool,
    repeat: Repeat,
    on_its_own: bool,
    random: impl FnOnce(usize) -> usize,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if on_its_own && repeat == Repeat::One {
        return Some(at);
    }
    if let Some(next) = asked_first(at, asked, len) {
        return Some(next);
    }
    if shuffle && len > 1 {
        let pick = random(len - 1);
        return Some(if pick >= at { pick + 1 } else { pick });
    }
    if at + 1 < len {
        return Some(at + 1);
    }
    (repeat == Repeat::All || !on_its_own).then_some(0)
}

// ---- Play next ---------------------------------------------------------------
//
// Songs put on with Play next stand right behind the playing one, and all that
// is known of them is how many they are: `asked`. They are heard before chance
// picks any other.

/// The first song asked for behind the one at `at`, if there is one.
pub fn asked_first(at: usize, asked: usize, len: usize) -> Option<usize> {
    (asked > 0 && at + 1 < len).then_some(at + 1)
}

/// How many are still to come once the song at `to` is on in place of the one
/// at `at`.
pub fn still_asked(at: usize, asked: usize, to: usize) -> usize {
    to.checked_sub(at).and_then(|on| asked.checked_sub(on)).unwrap_or(0)
}

/// Where a song queued at `from` has to go to follow the one at `playing`.
/// One from before it makes the playing song move up by one as it leaves.
pub fn right_behind(playing: usize, from: usize) -> usize {
    if from < playing { playing } else { playing + 1 }
}

/// Whether the song at `lined_up`, handed to the player to follow the one at
/// `at`, is to give way to one asked for now: chance picked it, or the queue
/// goes round to it. One that is next in the queue anyway stays the next, and
/// so does a song that repeats.
pub fn gives_way(at: usize, asked: usize, lined_up: usize, shuffle: bool) -> bool {
    lined_up != at && (lined_up != at + 1 || (shuffle && asked == 0))
}

/// Where things are once songs asked for were put in.
#[derive(Debug, PartialEq)]
pub struct Asked {
    /// Where the first of them goes.
    pub place: usize,
    pub asked: usize,
    pub lined_up: Option<usize>,
}

/// Put in `added` songs that were asked for: right behind the one at `at`, or
/// behind the one after it if that is already lined up. That one is then heard
/// before them whatever happens, and counts as one of them.
pub fn put_next(at: usize, asked: usize, lined_up: Option<usize>, added: usize) -> Asked {
    let first = lined_up == Some(at + 1);
    let place = at + 1 + usize::from(first);
    Asked {
        place,
        asked: asked.max(usize::from(first)) + added,
        lined_up: lined_up.map(|lined_up| if lined_up >= place { lined_up + added } else { lined_up }),
    }
}

/// Where the one at `playing` is and how many are still asked for, once the
/// song at `place` was taken out of the queue. That is not the playing one.
pub fn removed(playing: usize, asked: usize, place: usize) -> (usize, usize) {
    let was_asked = place > playing && place <= playing + asked;
    (playing - usize::from(place < playing), asked - usize::from(was_asked))
}

/// Where Previous goes, `elapsed` seconds into the song at `at`. As in most
/// players the song starts over first, and a second press goes back.
pub fn before(len: usize, at: usize, elapsed: u32) -> usize {
    match at {
        _ if elapsed > 3 => at,
        0 => len.saturating_sub(1),
        _ => at - 1,
    }
}

/// Whether `next` comes right after `song` on the album both are on, as disc
/// and number.
pub fn follows_on(song: (u32, u32), next: (u32, u32)) -> bool {
    match song.0 == next.0 {
        true => next.1 == song.1 + 1,
        false => next.0 == song.0 + 1 && next.1 <= 1,
    }
}

/// `items` in a random order. `random` gives a number below the one it gets.
pub fn mixed<T>(mut items: Vec<T>, mut random: impl FnMut(usize) -> usize) -> Vec<T> {
    // From the end, swap each with one of those not placed yet, or itself.
    for last in (1..items.len()).rev() {
        items.swap(last, random(last + 1));
    }
    items
}

/// Move the item at `from` to where `to` is. Gives back where the one at
/// `playing` is afterwards and how many behind it are asked for, or nothing
/// when there was nothing to move.
pub fn moved<T>(queue: &mut Vec<T>, playing: usize, asked: usize, from: usize, to: usize) -> Option<(usize, usize)> {
    if from == to || from >= queue.len() || to >= queue.len() {
        return None;
    }
    let item = queue.remove(from);
    queue.insert(to, item);
    if from == playing {
        // It leaves those behind that it went past, or all of them.
        return Some((to, still_asked(from, asked, to)));
    }
    let (at, left) = removed(playing, asked, from);
    if to <= at {
        return Some((at + 1, left));
    }
    // Dropped among those asked for, it is heard in its turn like them.
    Some((at, left + usize::from(to <= at + asked)))
}

/// Where things are in a queue that some songs were taken out of.
#[derive(Debug, PartialEq)]
pub struct Thinned {
    /// The playing song, or the one after it if that was taken out. Can be
    /// past the end when nothing follows.
    pub at: usize,
    /// Whether the playing song was taken out.
    pub playing_went: bool,
    /// How many songs right behind that one are still asked for.
    pub asked: usize,
    pub lined_up: Option<usize>,
}

/// Take the songs that `gone` picks out of a queue. `lined_up` has already
/// been handed to the player to follow the one at `at`, so it stays for as
/// long as that one does. `None` when nothing had to go.
pub fn thinned<T>(
    queue: &mut Vec<T>,
    at: usize,
    asked: usize,
    lined_up: Option<usize>,
    gone: impl Fn(&T) -> bool,
) -> Option<Thinned> {
    let playing_went = queue.get(at).is_some_and(&gone);
    let lined_up = lined_up.filter(|_| !playing_went);
    let stays: Vec<bool> = queue.iter().enumerate().map(|(n, item)| lined_up == Some(n) || !gone(item)).collect();
    if stays.iter().all(|stays| *stays) {
        return None;
    }
    // A place moves up by as many as went before it.
    let now = |place: usize| stays.iter().take(place).filter(|stays| **stays).count();
    let left = stays.iter().skip(at + 1).take(asked).filter(|stays| **stays).count();
    // The first of them takes over from a playing one that went.
    let asked = left.saturating_sub(usize::from(playing_went));
    let thinned = Thinned { at: now(at), playing_went, asked, lined_up: lined_up.map(now) };
    let mut each = stays.iter();
    queue.retain(|_| each.next().is_some_and(|stays| *stays));
    Some(thinned)
}

/// Numbers that look random, without a crate for it (xorshift64).
pub struct Dice(u64);

impl Dice {
    pub fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Self(now.map_or(1, |now| now.as_nanos() as u64) | 1)
    }

    /// The same numbers each time.
    #[cfg(test)]
    pub fn seeded(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most.max(1) as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never(_: usize) -> usize {
        panic!("nothing random was wanted")
    }

    #[test]
    fn a_queue_ends_or_goes_round() {
        assert_eq!(follows(3, 0, 0, false, Repeat::Off, true, never), Some(1));
        assert_eq!(follows(3, 2, 0, false, Repeat::Off, true, never), None);
        assert_eq!(follows(3, 2, 0, false, Repeat::All, true, never), Some(0));
        assert_eq!(follows(3, 2, 0, false, Repeat::Off, false, never), Some(0), "Next goes round by hand");
        assert_eq!(follows(0, 0, 0, false, Repeat::All, true, never), None);
    }

    #[test]
    fn one_song_repeats_until_next_is_pressed() {
        assert_eq!(follows(3, 1, 0, true, Repeat::One, true, never), Some(1));
        assert_eq!(follows(3, 1, 0, false, Repeat::One, false, never), Some(2));
    }

    #[test]
    fn shuffle_never_picks_the_playing_song() {
        for pick in 0..3 {
            let next = follows(4, 2, 0, true, Repeat::Off, true, |below| {
                assert_eq!(below, 3);
                pick
            });
            assert_ne!(next, Some(2));
        }
        assert_eq!(follows(1, 0, 0, true, Repeat::Off, true, never), None, "one song cannot be shuffled");
    }

    #[test]
    fn previous_starts_over_first() {
        assert_eq!(before(5, 2, 10), 2);
        assert_eq!(before(5, 2, 3), 1);
        assert_eq!(before(5, 0, 0), 4);
    }

    #[test]
    fn songs_that_follow_each_other_on_an_album_are_known() {
        assert!(follows_on((1, 3), (1, 4)));
        assert!(follows_on((1, 12), (2, 1)), "over to the next disc");
        assert!(!follows_on((1, 3), (1, 5)));
        assert!(!follows_on((1, 3), (1, 3)), "a song again is not joined to itself");
        assert!(!follows_on((1, 0), (1, 0)), "nor are songs without numbers");
        assert!(!follows_on((1, 12), (2, 2)));
    }

    #[test]
    fn the_playing_song_is_followed_when_songs_are_moved() {
        // (playing, from, to) -> where the playing one is.
        for (playing, from, to) in [(1, 1, 3), (1, 0, 2), (2, 4, 0), (2, 0, 1), (0, 3, 1), (4, 0, 4)] {
            let mut queue = vec!['a', 'b', 'c', 'd', 'e'];
            let (was, item) = (queue[playing], queue[from]);
            let (now, _) = moved(&mut queue, playing, 0, from, to).expect("moved");
            assert_eq!(queue[now], was, "{playing} {from} {to}");
            assert_eq!(queue[to], item);
        }
        let mut queue = vec!['a', 'b'];
        assert_eq!(moved(&mut queue, 0, 0, 1, 1), None);
        assert_eq!(moved(&mut queue, 0, 0, 0, 2), None);
    }

    #[test]
    fn a_hidden_sources_songs_leave_the_queue() {
        let mut queue = vec![1, 20, 3, 40, 5];
        let thin = thinned(&mut queue, 2, 0, Some(3), |n| *n >= 10).expect("some went");
        assert_eq!(queue, [1, 3, 40, 5], "the one lined up stays");
        assert_eq!(thin, Thinned { at: 1, playing_went: false, asked: 0, lined_up: Some(2) });

        let mut queue = vec![1, 20];
        let thin = thinned(&mut queue, 1, 0, None, |n| *n >= 10).expect("some went");
        assert_eq!(thin, Thinned { at: 1, playing_went: true, asked: 0, lined_up: None });
        assert_eq!(thinned(&mut queue, 0, 0, None, |n| *n >= 10), None);
    }

    #[test]
    fn songs_asked_for_are_heard_before_chance_picks_again() {
        let (len, mut at, mut asked) = (8, 2, 3);
        for heard in [3, 4, 5] {
            let next = follows(len, at, asked, true, Repeat::Off, true, never).expect("goes on");
            assert_eq!(next, heard);
            (at, asked) = (next, still_asked(at, asked, next));
        }
        assert_eq!(asked, 0);
        assert_eq!(follows(len, at, asked, true, Repeat::Off, true, |_| 0), Some(0), "then by chance again");
    }

    #[test]
    fn a_song_that_repeats_lets_those_asked_for_wait() {
        assert_eq!(follows(4, 1, 1, true, Repeat::One, true, never), Some(1));
        assert_eq!(still_asked(1, 1, 1), 1);
        assert_eq!(follows(4, 1, 1, true, Repeat::One, false, never), Some(2), "the Next button takes it");
    }

    #[test]
    fn another_song_put_on_leaves_those_asked_for_behind() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(|to| still_asked(1, 2, to)), [0, 2, 1, 0, 0, 0]);
    }

    #[test]
    fn songs_asked_for_go_in_front_of_those_before_them() {
        assert_eq!(put_next(2, 0, None, 3), Asked { place: 3, asked: 3, lined_up: None });
        assert_eq!(put_next(2, 3, None, 1), Asked { place: 3, asked: 4, lined_up: None });
        // The only song there is.
        assert_eq!(put_next(0, 0, None, 1), Asked { place: 1, asked: 1, lined_up: None });
        assert_eq!(follows(2, 0, 1, true, Repeat::Off, true, never), Some(1));
    }

    #[test]
    fn songs_asked_for_in_a_songs_last_seconds_follow_the_one_lined_up() {
        // The next in the queue, whether it was asked for itself or not.
        for before in [0, 1] {
            let put = put_next(2, before, Some(3), 2);
            assert_eq!(put, Asked { place: 4, asked: 3, lined_up: Some(3) });
            assert_eq!(still_asked(2, put.asked, 3), 2, "both are left once it plays");
        }
        // One that repeats.
        assert_eq!(put_next(2, 1, Some(2), 2), Asked { place: 3, asked: 3, lined_up: Some(2) });
        // And one from elsewhere stays the same song.
        assert_eq!(put_next(2, 0, Some(5), 2), Asked { place: 3, asked: 2, lined_up: Some(7) });
        assert_eq!(put_next(2, 0, Some(0), 2), Asked { place: 3, asked: 2, lined_up: Some(0) });
    }

    #[test]
    fn a_song_lined_up_by_chance_gives_way_to_one_asked_for() {
        assert!(gives_way(2, 0, 5, true));
        assert!(gives_way(2, 0, 3, true), "though it is the next in the queue");
        assert!(!gives_way(2, 1, 3, true), "it was asked for itself");
        assert!(!gives_way(2, 0, 3, false), "it is next without shuffle");
        assert!(gives_way(2, 0, 0, false), "the queue goes round to it");
        assert!(!gives_way(2, 0, 2, true) && !gives_way(2, 0, 2, false), "a song that repeats");
    }

    #[test]
    fn songs_asked_for_are_still_known_when_others_are_moved_or_taken_out() {
        const LEN: usize = 7;
        // Every place, with the songs named after where they were.
        for at in 0..LEN {
            for asked in 0..LEN - at {
                let was_asked = |song: usize| song > at && song <= at + asked;
                for from in 0..LEN {
                    for to in (0..LEN).filter(|to| *to != from) {
                        let mut queue: Vec<usize> = (0..LEN).collect();
                        let (now, left) = moved(&mut queue, at, asked, from, to).expect("moved");
                        let what = format!("{asked} asked for behind {at}, {from} goes to {to}: {queue:?}, {now}, {left}");
                        assert_eq!(queue[now], at, "{what}");
                        let still = &queue[now + 1..=now + left];
                        if from == at {
                            assert!(still.iter().all(|song| was_asked(*song)), "{what}");
                            assert!(queue.get(now + left + 1).is_none_or(|song| !was_asked(*song)), "{what}");
                            continue;
                        }
                        // All the others are, and that one if it is among them.
                        assert!((0..LEN).filter(|song| was_asked(*song) && *song != from).all(|song| still.contains(&song)), "{what}");
                        assert!(still.iter().all(|song| was_asked(*song) || *song == from), "{what}");
                        assert!(still.last().is_none_or(|song| was_asked(*song)), "{what}");
                    }
                    if from != at {
                        let (now, left) = removed(at, asked, from);
                        let queue: Vec<usize> = (0..LEN).filter(|song| *song != from).collect();
                        assert_eq!(queue[now], at);
                        let still: Vec<usize> = (0..LEN).filter(|song| was_asked(*song) && *song != from).collect();
                        assert_eq!(queue[now + 1..=now + left], still, "{asked} asked for behind {at}, without {from}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_queued_song_goes_right_after_the_playing_one() {
        for (playing, from) in [(1, 3), (2, 0), (0, 1), (3, 2)] {
            let mut queue = vec!["a", "b", "c", "d"];
            let (now, song) = (queue[playing], queue[from]);
            let to = right_behind(playing, from);
            let at = moved(&mut queue, playing, 0, from, to).map_or(playing, |(at, _)| at);
            assert_eq!((queue[at], queue[at + 1]), (now, song), "from {from} with {playing} playing");
        }
        // In front of the two asked for before, and one of them from then on.
        let mut queue = vec!['a', 'b', 'c', 'd', 'e'];
        assert_eq!(moved(&mut queue, 1, 2, 0, right_behind(1, 0)), Some((0, 3)));
        assert_eq!(queue, ['b', 'a', 'c', 'd', 'e']);
    }

    #[test]
    fn songs_asked_for_are_counted_again_when_a_source_goes() {
        let mut queue = vec![1, 2, 30, 4, 50, 6];
        let thin = thinned(&mut queue, 1, 3, None, |n| *n >= 10).expect("some went");
        assert_eq!(thin, Thinned { at: 1, playing_went: false, asked: 1, lined_up: None });

        // The first of them that is left takes over.
        let mut queue = vec![1, 20, 30, 4, 5, 6];
        let thin = thinned(&mut queue, 1, 3, None, |n| *n >= 10).expect("some went");
        assert_eq!((queue[thin.at], thin.playing_went, thin.asked), (4, true, 1));

        let mut queue = vec![1, 20, 30, 4];
        let thin = thinned(&mut queue, 1, 1, None, |n| *n >= 10).expect("some went");
        assert_eq!((queue[thin.at], thin.asked), (4, 0));
    }

    #[test]
    fn a_mixed_list_has_every_song_once() {
        let mut dice = Dice::new();
        let mut mix = mixed((0..50).collect(), |below| dice.below(below));
        assert_ne!(mix, (0..50).collect::<Vec<_>>());
        mix.sort();
        assert_eq!(mix, (0..50).collect::<Vec<_>>());
    }
}

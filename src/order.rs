//! What plays after what. Plain rules over places in a queue, with nothing in
//! them of the sound or the screen, so that they can be tested as they are.
//! They are the desktop app's rules.

use symphh_engine::config::Repeat;

/// Where a queue goes from the song at `at`. `on_its_own` is for a song that
/// ran out; a skip by hand ignores repeating one song, and goes round at the
/// end. `random` gives a number below the one it gets.
pub fn follows(
    len: usize,
    at: usize,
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
    if shuffle && len > 1 {
        let pick = random(len - 1);
        return Some(if pick >= at { pick + 1 } else { pick });
    }
    if at + 1 < len {
        return Some(at + 1);
    }
    (repeat == Repeat::All || !on_its_own).then_some(0)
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
/// `playing` is afterwards, or nothing when there was nothing to move.
pub fn moved<T>(queue: &mut Vec<T>, playing: usize, from: usize, to: usize) -> Option<usize> {
    if from == to || from >= queue.len() || to >= queue.len() {
        return None;
    }
    let item = queue.remove(from);
    queue.insert(to, item);
    Some(match playing {
        at if at == from => to,
        at if from < at && at <= to => at - 1,
        at if to <= at && at < from => at + 1,
        at => at,
    })
}

/// Where things are in a queue that some songs were taken out of.
#[derive(Debug, PartialEq)]
pub struct Thinned {
    /// The playing song, or the one after it if that was taken out. Can be
    /// past the end when nothing follows.
    pub at: usize,
    /// Whether the playing song was taken out.
    pub playing_went: bool,
    pub lined_up: Option<usize>,
}

/// Take the songs that `gone` picks out of a queue. `lined_up` has already
/// been handed to the player to follow the one at `at`, so it stays for as
/// long as that one does. `None` when nothing had to go.
pub fn thinned<T>(
    queue: &mut Vec<T>,
    at: usize,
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
    let thinned = Thinned { at: now(at), playing_went, lined_up: lined_up.map(now) };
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
        assert_eq!(follows(3, 0, false, Repeat::Off, true, never), Some(1));
        assert_eq!(follows(3, 2, false, Repeat::Off, true, never), None);
        assert_eq!(follows(3, 2, false, Repeat::All, true, never), Some(0));
        assert_eq!(follows(3, 2, false, Repeat::Off, false, never), Some(0), "Next goes round by hand");
        assert_eq!(follows(0, 0, false, Repeat::All, true, never), None);
    }

    #[test]
    fn one_song_repeats_until_next_is_pressed() {
        assert_eq!(follows(3, 1, true, Repeat::One, true, never), Some(1));
        assert_eq!(follows(3, 1, false, Repeat::One, false, never), Some(2));
    }

    #[test]
    fn shuffle_never_picks_the_playing_song() {
        for pick in 0..3 {
            let next = follows(4, 2, true, Repeat::Off, true, |below| {
                assert_eq!(below, 3);
                pick
            });
            assert_ne!(next, Some(2));
        }
        assert_eq!(follows(1, 0, true, Repeat::Off, true, never), None, "one song cannot be shuffled");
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
            let now = moved(&mut queue, playing, from, to).expect("moved");
            assert_eq!(queue[now], was, "{playing} {from} {to}");
            assert_eq!(queue[to], item);
        }
        let mut queue = vec!['a', 'b'];
        assert_eq!(moved(&mut queue, 0, 1, 1), None);
        assert_eq!(moved(&mut queue, 0, 0, 2), None);
    }

    #[test]
    fn a_hidden_sources_songs_leave_the_queue() {
        let mut queue = vec![1, 20, 3, 40, 5];
        let thin = thinned(&mut queue, 2, Some(3), |n| *n >= 10).expect("some went");
        assert_eq!(queue, [1, 3, 40, 5], "the one lined up stays");
        assert_eq!(thin, Thinned { at: 1, playing_went: false, lined_up: Some(2) });

        let mut queue = vec![1, 20];
        let thin = thinned(&mut queue, 1, None, |n| *n >= 10).expect("some went");
        assert_eq!(thin, Thinned { at: 1, playing_went: true, lined_up: None });
        assert_eq!(thinned(&mut queue, 0, None, |n| *n >= 10), None);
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

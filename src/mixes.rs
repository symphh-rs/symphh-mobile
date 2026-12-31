//! What the buttons at the top of Home play: a hand of songs dealt from the
//! library.

use symphh_engine::library::Library;

use crate::order;

/// How many songs a mix has, and how many albums one of albums.
const SONGS: usize = 100;
const ALBUMS: usize = 12;
/// A decade with fewer songs than this is only dealt where none has more.
const ENOUGH: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mix {
    Songs,
    /// Whole albums, each in its order.
    Albums,
    /// Songs that came out in the same ten years.
    Decade,
}

/// The songs of a mix, as places in the library, and what there is to say
/// about them. `random` gives a number below the one it gets.
pub fn dealt(mix: Mix, library: &Library, mut random: impl FnMut(usize) -> usize) -> (Vec<usize>, Option<String>) {
    let all = 0..library.shown_tracks;
    match mix {
        Mix::Songs => (some(all.collect(), &mut random), None),
        Mix::Albums => {
            let albums = order::mixed((0..library.shown_albums).collect(), &mut random);
            (albums.into_iter().take(ALBUMS).flat_map(|album| library.albums[album].tracks.clone()).collect(), None)
        }
        Mix::Decade => {
            let mut decades = decades(all.map(|song| (song, library.tracks[song].year)));
            if decades.iter().any(|(_, songs)| songs.len() >= ENOUGH) {
                decades.retain(|(_, songs)| songs.len() >= ENOUGH);
            }
            if decades.is_empty() {
                return (Vec::new(), Some("None of your songs says what year it is from".into()));
            }
            let (decade, songs) = decades.swap_remove(random(decades.len()));
            (some(songs, &mut random), Some(format!("Songs from the {decade}s")))
        }
    }
}

fn some(songs: Vec<usize>, random: &mut impl FnMut(usize) -> usize) -> Vec<usize> {
    let mut mixed = order::mixed(songs, random);
    mixed.truncate(SONGS);
    mixed
}

/// Songs by the ten years they came out in, the earliest first. Those without
/// a year are in none.
fn decades(songs: impl Iterator<Item = (usize, Option<u32>)>) -> Vec<(u32, Vec<usize>)> {
    let mut decades: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for (song, year) in songs {
        // Some files say 0 where they know nothing.
        if let Some(year) = year.filter(|year| *year >= 1000) {
            decades.entry(year / 10 * 10).or_default().push(song);
        }
    }
    decades.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::{SONGS, decades, some};

    #[test]
    fn songs_are_put_with_their_decade() {
        let songs = [(0, Some(1999)), (1, Some(2003)), (2, None), (3, Some(1990)), (4, Some(0)), (5, Some(2009))];
        assert_eq!(decades(songs.into_iter()), [(1990, vec![0, 3]), (2000, vec![1, 5])]);
    }

    #[test]
    fn a_mix_is_no_longer_than_it_should_be() {
        assert_eq!(some((0..5000).collect(), &mut |below| below / 2).len(), SONGS);
        let mut few = some(vec![7, 8, 9], &mut |_| 0);
        few.sort_unstable();
        assert_eq!(few, [7, 8, 9], "and has each song once");
    }
}

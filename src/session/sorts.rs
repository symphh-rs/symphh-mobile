//! The orders the lists of the library can be in.

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};
use symphh_engine::history::History;
use symphh_engine::library::Library;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackSort {
    Added,
    Title,
    Artist,
    Album,
    Year,
    Length,
    Played,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlbumSort {
    Added,
    Title,
    Artist,
    Year,
    Songs,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtistSort {
    Name,
    Added,
    Songs,
}

/// The places of all tracks that are shown. What is new, long or much comes
/// first, and with `back` last.
pub fn tracks(library: &Library, history: &History, sort: TrackSort, back: bool) -> Vec<usize> {
    let all = &library.tracks;
    let count = library.shown_tracks;
    match sort {
        TrackSort::Added => by(count, back, |place| newest(all[place].added)),
        TrackSort::Title => by(count, back, |place| Some(all[place].title.to_lowercase())),
        TrackSort::Artist => by(count, back, |place| Some(all[place].album_artist.to_lowercase())),
        TrackSort::Album => by(count, back, |place| Some(all[place].album.to_lowercase())),
        TrackSort::Year => by(count, back, |place| all[place].year.map(Reverse)),
        TrackSort::Length => by(count, back, |place| Some(Reverse(all[place].secs)).filter(|secs| secs.0 > 0)),
        TrackSort::Played => {
            let mut played = vec![0; all.len()];
            for song in &history.played {
                if let Some(&place) = library.by_key.get(&song.track) {
                    played[place] = song.count;
                }
            }
            by(count, back, |place| Some(Reverse(played[place])))
        }
    }
}

/// The same for the albums.
pub fn albums(library: &Library, sort: AlbumSort, back: bool) -> Vec<usize> {
    let all = &library.albums;
    let count = library.shown_albums;
    match sort {
        AlbumSort::Added => by(count, back, |place| newest(all[place].added)),
        AlbumSort::Title => by(count, back, |place| Some(all[place].title.to_lowercase())),
        AlbumSort::Artist => by(count, back, |place| Some(all[place].artist.to_lowercase())),
        AlbumSort::Year => by(count, back, |place| all[place].year.map(Reverse)),
        AlbumSort::Songs => by(count, back, |place| Some(Reverse(all[place].tracks.len()))),
    }
}

/// And for the artists.
pub fn artists(library: &Library, sort: ArtistSort, back: bool) -> Vec<usize> {
    let all = &library.artists;
    let of = |place: usize| all[place].albums.iter().map(|&album| &library.albums[album]);
    match sort {
        ArtistSort::Name => by(all.len(), back, |place| Some(all[place].name.to_lowercase())),
        ArtistSort::Added => by(all.len(), back, |place| of(place).filter_map(|album| newest(album.added)).min()),
        ArtistSort::Songs => by(all.len(), back, |place| Some(Reverse(of(place).map(|album| album.tracks.len()).sum::<usize>()))),
    }
}

/// When something was added, the latest first. Nothing where that is unknown.
fn newest(added: i64) -> Option<Reverse<i64>> {
    (added > 0).then_some(Reverse(added))
}

/// The first `count` places by their keys, or the other way round. Those
/// without a key come last both ways. Those with the same one stay in the
/// library's own order both ways: by artist, album, disc and number.
fn by<K: Ord>(count: usize, back: bool, key: impl Fn(usize) -> Option<K>) -> Vec<usize> {
    let (mut keyed, mut without) = (Vec::with_capacity(count), Vec::new());
    for place in 0..count {
        match key(place) {
            Some(key) => keyed.push((key, place)),
            None => without.push(place),
        }
    }
    keyed.sort_by(|(a, _), (b, _)| if back { b.cmp(a) } else { a.cmp(b) });
    keyed.into_iter().map(|(_, place)| place).chain(without).collect()
}

#[cfg(test)]
mod tests {
    use symphh_engine::history::History;
    use symphh_engine::library::{Library, Locator, Track};

    use super::{AlbumSort, ArtistSort, TrackSort, albums, artists, tracks};

    fn track(title: &str, artist: &str, album: &str, number: u32) -> Track {
        Track {
            source_id: "s".into(),
            locator: Locator::Subsonic(format!("{artist}/{album}/{title}")),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            disc: 1,
            number,
            secs: 60,
            added: 0,
            cover: None,
            cover_id: None,
            bitrate: None,
            format: None,
            bit_depth: None,
            sample_rate: None,
            gain_track: None,
            gain_album: None,
            year: None,
        }
    }

    /// In the library's own order: a1, a2, b1, c1, c2, c3.
    fn library() -> Library {
        let of = |title: &str, artist: &str, album: &str, number, (added, year, secs)| Track {
            added,
            year,
            secs,
            ..track(title, artist, album, number)
        };
        Library::build(vec![
            of("c3", "Cho", "Same", 3, (7, Some(1999), 0)),
            of("B1", "bee", "same", 1, (9, None, 90)),
            of("a1", "Aru", "Harbour", 1, (5, Some(2021), 120)),
            of("c1", "Cho", "Same", 1, (0, Some(1999), 90)),
            of("a2", "Aru", "Harbour", 2, (5, Some(2021), 200)),
            of("c2", "Cho", "Same", 2, (7, Some(2005), 90)),
        ])
    }

    fn played(library: &Library, songs: &[(&str, u32)]) -> History {
        let mut history = History::default();
        for &(title, times) in songs {
            let track = library.tracks.iter().find(|track| track.title == title).unwrap();
            (0..times).for_each(|_| history.record(&track.key(), 1));
        }
        history
    }

    fn sorted(sort: TrackSort, back: bool) -> String {
        let library = library();
        let history = played(&library, &[("c2", 3), ("a2", 1), ("B1", 3)]);
        let titles = tracks(&library, &history, sort, back).into_iter().map(|place| library.tracks[place].title.to_lowercase());
        titles.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn tracks_go_either_way_with_ties_in_the_librarys_order() {
        let both = |sort| [sorted(sort, false), sorted(sort, true)];
        assert_eq!(both(TrackSort::Added), ["b1 c2 c3 a1 a2 c1", "a1 a2 c2 c3 b1 c1"], "not known of c1");
        assert_eq!(both(TrackSort::Title), ["a1 a2 b1 c1 c2 c3", "c3 c2 c1 b1 a2 a1"]);
        assert_eq!(both(TrackSort::Artist), ["a1 a2 b1 c1 c2 c3", "c1 c2 c3 b1 a1 a2"], "albums are not turned round");
        assert_eq!(both(TrackSort::Album), ["a1 a2 b1 c1 c2 c3", "b1 c1 c2 c3 a1 a2"]);
        assert_eq!(both(TrackSort::Year), ["a1 a2 c2 c1 c3 b1", "c1 c3 c2 a1 a2 b1"], "b1 has none");
        assert_eq!(both(TrackSort::Length), ["a2 a1 b1 c1 c2 c3", "b1 c1 c2 a1 a2 c3"], "not known of c3");
        assert_eq!(both(TrackSort::Played), ["b1 c2 a2 a1 c1 c3", "a1 c1 c3 a2 b1 c2"], "never is a number too");
    }

    #[test]
    fn albums_go_either_way() {
        let mut tracks: Vec<Track> = library().tracks;
        tracks.push(Track { added: 3, year: Some(2010), ..track("d1", "Dee", "All", 1) });
        let library = Library::build(tracks);
        let names = |sort, back| -> String {
            let artists = albums(&library, sort, back).into_iter().map(|place| library.albums[place].artist.to_lowercase());
            artists.collect::<Vec<_>>().join(" ")
        };
        let both = |sort| [names(sort, false), names(sort, true)];
        assert_eq!(both(AlbumSort::Added), ["bee cho aru dee", "dee aru cho bee"]);
        assert_eq!(both(AlbumSort::Title), ["dee aru bee cho", "bee cho aru dee"]);
        assert_eq!(both(AlbumSort::Artist), ["aru bee cho dee", "dee cho bee aru"]);
        assert_eq!(both(AlbumSort::Year), ["aru dee cho bee", "cho dee aru bee"], "none is known of bee's");
        assert_eq!(both(AlbumSort::Songs), ["cho aru bee dee", "bee dee aru cho"]);
    }

    #[test]
    fn artists_go_either_way() {
        let mut tracks: Vec<Track> = library().tracks;
        tracks.push(track("d1", "Dee", "Undated", 1));
        let library = Library::build(tracks);
        let names = |sort, back| -> String {
            let names = artists(&library, sort, back).into_iter().map(|place| library.artists[place].name.to_lowercase());
            names.collect::<Vec<_>>().join(" ")
        };
        let both = |sort| [names(sort, false), names(sort, true)];
        assert_eq!(both(ArtistSort::Name), ["aru bee cho dee", "dee cho bee aru"]);
        assert_eq!(both(ArtistSort::Added), ["bee cho aru dee", "aru cho bee dee"], "not known of dee");
        assert_eq!(both(ArtistSort::Songs), ["cho aru bee dee", "bee dee aru cho"]);
    }

    #[test]
    fn the_orders_there_were_before_are_as_they_were() {
        let library = library();
        let own: crate::session::own::Own = serde_json::from_str("{}").unwrap();
        let history = History::default();
        assert_eq!(tracks(&library, &history, own.track_sort, own.track_sort_back), library.recent_tracks);
        assert_eq!(albums(&library, own.album_sort, own.album_sort_back), library.recent_albums);
        assert_eq!(artists(&library, own.artist_sort, own.artist_sort_back), (0..library.artists.len()).collect::<Vec<_>>());
        assert_eq!(tracks(&library, &history, TrackSort::Artist, false), (0..library.shown_tracks).collect::<Vec<_>>());
        assert_eq!(albums(&library, AlbumSort::Artist, false), (0..library.shown_albums).collect::<Vec<_>>());
    }
}

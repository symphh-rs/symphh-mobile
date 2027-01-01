//! What is remembered between launches besides what the engine keeps itself:
//! each source's songs, so that the library shows at once, and also when its
//! server is out of reach.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use symphh_engine::config;
use symphh_engine::library::{SourceArtist, Track, TrackKey};
use symphh_engine::sources::subsonic::PlaylistInfo;

use super::ServerPlaylists;
use crate::place::Place;

/// A source as it was last read. The engine's own types for artists and
/// playlists cannot be written down, so they are spelled out here.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Remembered {
    pub tracks: Vec<Track>,
    artists: Vec<Artist>,
    playlists: Vec<List>,
}

#[derive(Serialize, Deserialize)]
struct Artist {
    name: String,
    id: Option<String>,
    picture_id: Option<String>,
    picture: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct List {
    id: String,
    name: String,
    songs: usize,
    smart: bool,
    /// Its songs, if it was ever opened.
    tracks: Option<Vec<TrackKey>>,
}

impl Remembered {
    pub fn of(tracks: Vec<Track>, artists: &[SourceArtist], playlists: Option<&ServerPlaylists>) -> Self {
        let artists = artists.iter().cloned().map(|artist| Artist {
            name: artist.name,
            id: artist.id,
            picture_id: artist.picture_id,
            picture: artist.picture,
        });
        let playlists = playlists.into_iter().flat_map(|kept| {
            kept.lists.iter().cloned().map(|list| List {
                tracks: kept.songs.get(&list.id).cloned(),
                id: list.id,
                name: list.name,
                songs: list.songs,
                smart: list.smart,
            })
        });
        Self { tracks, artists: artists.collect(), playlists: playlists.collect() }
    }

    pub fn artists(&self) -> Vec<SourceArtist> {
        let whole = |artist: &Artist| SourceArtist {
            name: artist.name.clone(),
            id: artist.id.clone(),
            picture_id: artist.picture_id.clone(),
            picture: artist.picture.clone(),
        };
        self.artists.iter().map(whole).collect()
    }

    pub fn playlists(&self) -> ServerPlaylists {
        let info = |list: &List| PlaylistInfo {
            id: list.id.clone(),
            name: list.name.clone(),
            songs: list.songs,
            smart: list.smart,
        };
        let songs: HashMap<_, _> =
            self.playlists.iter().filter_map(|list| Some((list.id.clone(), list.tracks.clone()?))).collect();
        ServerPlaylists { lists: self.playlists.iter().map(info).collect(), error: None, songs }
    }

    pub fn load(place: &Place, source: &str) -> Option<Self> {
        let text = std::fs::read_to_string(file(place, source)).ok()?;
        serde_json::from_str(&text).inspect_err(|err| log::warn!("the library kept for {source}: {err}")).ok()
    }

    pub fn save(&self, place: &Place, source: &str) -> Result<()> {
        write(&file(place, source), &serde_json::to_string(self)?)
    }
}

/// Which song was on, and where in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub track: TrackKey,
    /// Its place in the queue, which can hold a song twice.
    pub at: usize,
    /// Seconds into it.
    pub elapsed: u32,
    pub shuffle: bool,
    /// How many songs right behind it were asked for with Play next.
    #[serde(default)]
    pub asked: usize,
}

impl Bookmark {
    pub fn load(place: &Place) -> Option<Self> {
        let text = std::fs::read_to_string(place.config.join("bookmark.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(&self, place: &Place) -> Result<()> {
        write(&place.config.join("bookmark.json"), &serde_json::to_string(self)?)
    }

    /// Where its song is in a queue: where it was, or else the first of it.
    pub fn place_in(&self, queue: &[Track]) -> Option<usize> {
        let is_it = |track: &Track| track.key() == self.track;
        match queue.get(self.at) {
            Some(track) if is_it(track) => Some(self.at),
            _ => queue.iter().position(is_it),
        }
    }

    /// How many songs behind it are still asked for, of those that `stays`
    /// leaves in the queue. None where the queue was another when it was noted.
    pub fn asked_in(&self, queue: &[Track], stays: impl Fn(&Track) -> bool) -> usize {
        if self.place_in(queue) != Some(self.at) {
            return 0;
        }
        queue.iter().skip(self.at + 1).take(self.asked).filter(|track| stays(track)).count()
    }
}

pub fn forget(place: &Place, source: &str) {
    let _ = std::fs::remove_file(file(place, source));
}

fn folder(place: &Place) -> PathBuf {
    place.config.join("library")
}

fn file(place: &Place, source: &str) -> PathBuf {
    folder(place).join(format!("{source}.json"))
}

/// Write a file whole or not at all.
pub(super) fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    }
    let half = path.with_extension("json.tmp");
    std::fs::write(&half, text).with_context(|| format!("writing {}", half.display()))?;
    std::fs::rename(&half, path).with_context(|| format!("replacing {}", path.display()))
}

/// Move a file that could not be read out of the way, so that it is still
/// there when a new one is written. Returns where it is now.
pub fn set_aside(path: &Path) -> Option<PathBuf> {
    match config::set_aside(path) {
        Ok(aside) => {
            log::warn!("{} is kept as {}", path.display(), aside.display());
            Some(aside)
        }
        Err(err) => {
            log::warn!("{} could not be set aside: {err}", path.display());
            None
        }
    }
}

/// Correct the paths in everything kept, when the app's own folder has another
/// name than the last time.
///
/// An iPhone gives an app a folder with a random name and may give it another
/// when it is updated, with everything in it moved along. Songs on the phone
/// and covers are kept by their whole path, so without this they would all be
/// gone after an update, likes and queue included.
pub fn follow_home(place: &Place) {
    let now = place.home.to_string_lossy().into_owned();
    let note = place.config.join("home.txt");
    let was = std::fs::read_to_string(&note).unwrap_or_default();
    if was == now {
        return;
    }
    if !was.is_empty() {
        let mut files = json_in(&place.config);
        files.extend(json_in(&folder(place)));
        for path in files {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Some(text) = rehomed(&text, &was, &now) else { continue };
            if let Err(err) = write(&path, &text) {
                // Not noted as done, so that the next start tries again.
                log::error!("paths not corrected: {err:#}");
                return;
            }
        }
        log::info!("the app's folder has another name now; the paths kept were corrected");
    }
    let noted = std::fs::create_dir_all(&place.config).and_then(|()| std::fs::write(&note, &now));
    if let Err(err) = noted {
        log::warn!("the app's folder was not noted: {err}");
    }
}

/// `text` with the folder `was` called `now`, or nothing if it is not in it.
fn rehomed(text: &str, was: &str, now: &str) -> Option<String> {
    let (was, now) = (format!("{was}/"), format!("{now}/"));
    text.contains(&was).then(|| text.replace(&was, &now))
}

fn json_in(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    files.filter(|path| path.extension().is_some_and(|kind| kind == "json")).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use symphh_engine::library::Locator;

    pub fn place(name: &str) -> Place {
        let base = std::env::temp_dir().join(format!("symphh-mobile-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("config")).unwrap();
        Place {
            config: base.join("config"),
            data: base.join("data"),
            cache: base.join("cache"),
            music: base.join("music"),
            log: base.join("symphh.log"),
            home: base,
        }
    }

    fn track(path: &str) -> Track {
        serde_json::from_value(serde_json::json!({
            "source_id": "phone-music", "locator": { "File": path }, "title": "A", "artist": "B", "album": "C",
            "album_artist": "B", "disc": 1, "number": 1, "secs": 60, "added": 0,
            "cover": null, "cover_id": null
        }))
        .unwrap()
    }

    #[test]
    fn songs_are_found_again_after_an_update_renames_the_folder() {
        let old = "/var/mobile/Containers/Data/Application/AAAA-1";
        let mut place = place("moved");
        let song = track(&format!("{old}/Documents/a.mp3"));
        Remembered::of(vec![song], &[], None).save(&place, "phone-music").unwrap();
        std::fs::write(place.config.join("home.txt"), old).unwrap();

        place.home = "/var/mobile/Containers/Data/Application/BBBB-2".into();
        follow_home(&place);
        let kept = Remembered::load(&place, "phone-music").unwrap();
        let now = PathBuf::from("/var/mobile/Containers/Data/Application/BBBB-2/Documents/a.mp3");
        assert_eq!(kept.tracks[0].locator, Locator::File(now));
        assert_eq!(std::fs::read_to_string(place.config.join("home.txt")).unwrap(), place.home.to_string_lossy());
        let _ = std::fs::remove_dir_all(place.config.parent().unwrap());
    }

    #[test]
    fn a_folder_whose_name_only_begins_the_same_is_left_alone() {
        assert_eq!(rehomed(r#""/a/b1/x""#, "/a/b", "/a/c"), None);
        assert_eq!(rehomed(r#""/a/b/x""#, "/a/b", "/a/c").as_deref(), Some(r#""/a/c/x""#));
    }

    #[test]
    fn a_second_file_set_aside_leaves_the_first() {
        let place = place("aside");
        let file = place.config.join("phone.json");
        let aside = ["first", "second"].map(|text| {
            std::fs::write(&file, text).unwrap();
            set_aside(&file).unwrap()
        });
        assert!(!file.exists());
        assert_eq!(aside.map(|aside| std::fs::read_to_string(aside).unwrap()), ["first", "second"]);
        assert_eq!(set_aside(&file), None, "there is none to set aside");
        let _ = std::fs::remove_dir_all(place.home);
    }

    #[test]
    fn the_bookmark_finds_its_song() {
        let queue = [track("/m/a.mp3"), track("/m/b.mp3"), track("/m/a.mp3")];
        let mark = |at, path: &str| Bookmark { track: track(path).key(), at, elapsed: 0, shuffle: false, asked: 0 };
        assert_eq!(mark(2, "/m/a.mp3").place_in(&queue), Some(2), "the second of two alike");
        assert_eq!(mark(9, "/m/b.mp3").place_in(&queue), Some(1), "the queue was another when it was noted");
        assert_eq!(mark(0, "/m/c.mp3").place_in(&queue), None);
    }

    #[test]
    fn songs_asked_for_are_still_known_at_the_next_start() {
        let queue = ["a", "b", "c", "d", "e"].map(|song| track(&format!("/m/{song}.mp3")));
        let mark = Bookmark { track: queue[1].key(), at: 1, elapsed: 0, shuffle: true, asked: 2 };
        let kept = serde_json::to_string(&mark).unwrap();
        let again: Bookmark = serde_json::from_str(&kept).unwrap();
        assert_eq!(again.asked_in(&queue, |_| true), 2);
        assert_eq!(again.asked_in(&queue, |song| song.key() != queue[2].key()), 1, "one went with its source");
        assert_eq!(again.asked_in(&queue[..3], |_| true), 1, "never more than there are");
        assert_eq!(again.asked_in(&queue[1..], |_| true), 0, "the queue is another");

        let before = kept.replace(r#","asked":2"#, "");
        assert_ne!(before, kept);
        let before: Bookmark = serde_json::from_str(&before).expect("one from the version before");
        assert_eq!((before.at, before.shuffle, before.asked), (1, true, 0));
    }

    #[test]
    fn a_source_is_remembered_whole() {
        let place = place("whole");
        let artist = SourceArtist { name: "B".into(), id: Some("7".into()), picture_id: None, picture: None };
        let song = track("/m/a.mp3");
        let list = PlaylistInfo { id: "p".into(), name: "Night".into(), songs: 1, smart: true };
        let lists = ServerPlaylists {
            songs: HashMap::from([("p".into(), vec![song.key()])]),
            lists: vec![list.clone()],
            error: Some("not kept".into()),
        };
        Remembered::of(vec![song.clone()], std::slice::from_ref(&artist), Some(&lists)).save(&place, "s").unwrap();
        let kept = Remembered::load(&place, "s").unwrap();
        assert_eq!(kept.tracks[0].key(), song.key());
        assert_eq!(kept.artists(), [artist]);
        let lists = kept.playlists();
        assert_eq!((lists.lists, lists.error), (vec![list], None));
        assert_eq!(lists.songs["p"], [song.key()]);
        forget(&place, "s");
        assert!(Remembered::load(&place, "s").is_none());
        let _ = std::fs::remove_dir_all(place.config.parent().unwrap());
    }
}

//! Settings that only the phone has. The ones it shares with the desktop app
//! are the engine's `Settings`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use symphh_engine::config::{StreamingFormat, Unread};
use symphh_engine::equaliser::Band;

use super::away::Tuned;
use super::keep;
use super::sorts::{AlbumSort, ArtistSort, TrackSort};
use crate::phone::Manners;
use crate::place::Place;

/// The visualiser's styles that only the phone has.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tall {
    Wave,
    Tunnel,
}

/// The buttons on the small player.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MiniButtons {
    Play,
    PlayNext,
    All,
}

/// What two taps on the big player's cover do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Twice {
    Nothing,
    Like,
    Pause,
    /// On its left half back, on its right half ahead, by `jump_secs`.
    Jump,
}

/// What a short sound of another app, such as a message arriving, does to the
/// music.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notices {
    /// It is turned down for as long, which Android does by itself.
    Quieter,
    Pause,
    Nothing,
}

/// What the big player shows when it comes up. Of its pages, all but `Last`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpensOn {
    /// Whatever it showed the last time.
    Last,
    Player,
    Lyrics,
    Queue,
    Visualiser,
}

/// What a tap on a song in a list does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TapPlays {
    /// The list plays from there.
    List,
    /// Only the song does.
    One,
    /// The song goes in the queue, after the one that is on.
    Next,
}

/// What swiping a song in a list to the side does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowSwipe {
    Nothing,
    PlayNext,
    Queue,
    Like,
    /// It asks for the playlist to put the song in.
    Playlist,
}

/// How the Library shows albums.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlbumsAs {
    Two,
    Three,
    List,
}

/// The four tabs along the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    Home,
    Library,
    Playlists,
    Search,
}

/// An equaliser curve that the person made and gave a name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub name: String,
    /// Decibels per band.
    pub gains: [f32; 10],
    /// In place of those ten, bands that stand anywhere, and the pre-amp that
    /// goes with them.
    #[serde(default)]
    pub bands: Vec<Band>,
    #[serde(default)]
    pub preamp: Option<f32>,
}

/// What is missing in the file, or not there at all, is as here. For the
/// visualiser that is as the desktop app draws it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    /// One of the phone's own styles, in place of the one in `Settings`.
    pub visual_tall: Option<Tall>,
    /// How strongly the visualiser answers to the sound, in percent.
    pub visual_strength: u32,
    /// How much more gently it moves than it has to, in percent.
    pub visual_smoothness: u32,
    /// How large it is drawn, in percent of the room there is.
    pub visual_size: u32,
    /// The cover stands in the middle of the styles that go round it.
    pub visual_cover: bool,
    /// The song's format and bitrate stand under its name there.
    pub visual_quality: bool,
    /// After how many seconds its buttons go. 0: they stay until it is tapped.
    pub visual_hides_after: u32,
    /// The screen stays on while it shows.
    pub visual_awake: bool,

    pub curves: Vec<Curve>,
    /// Each pair of headphones has an equaliser of its own.
    pub per_ears: bool,
    pub tuned: Vec<Tuned>,

    pub mini_buttons: MiniButtons,
    /// The small player goes to another song when it is swiped sideways, and
    /// so does the big one when its cover is.
    pub mini_swipe: bool,
    pub cover_swipe: bool,
    pub cover_twice: Twice,
    /// The big player comes up when a song in a list is tapped.
    pub opens_by_itself: bool,
    pub opens_on: OpensOn,
    /// The last page is also the first one after the next start. `last_side`
    /// is which one that was.
    pub keeps_side: bool,
    pub last_side: OpensOn,
    /// The time that is left stands at the right of the seek bar, in place of
    /// the song's length.
    pub time_left: bool,
    /// Previous and Next wind the song for as long as they are held.
    pub hold_seeks: bool,
    /// The format and bitrate stand over the cover.
    pub player_quality: bool,
    pub tap_plays: TapPlays,
    pub row_swipe_right: RowSwipe,
    pub row_swipe_left: RowSwipe,

    /// Rows in lists are lower, so that more of them fit.
    pub compact: bool,
    pub row_covers: bool,
    pub albums_as: AlbumsAs,
    /// The orders of the three lists in the library, each of which can be
    /// turned round.
    pub track_sort: TrackSort,
    pub track_sort_back: bool,
    pub album_sort: AlbumSort,
    pub album_sort_back: bool,
    pub artist_sort: ArtistSort,
    pub artist_sort_back: bool,
    /// What a server writes about an artist stands on their page.
    pub artist_words: bool,
    /// The tab the app opens on, and those that are not shown. Home always
    /// is: the way to the settings is there.
    pub first_tab: Tab,
    pub hidden_tabs: Vec<Tab>,

    /// Home begins with the app's sign, and with buttons that play a mix.
    pub home_sign: bool,
    pub home_mixes: bool,

    /// Lyrics stand in the middle, not at the left.
    pub lyrics_middle: bool,
    /// A tap on a line goes to where it is sung.
    pub lyrics_tap: bool,
    pub lyrics_awake: bool,
    /// Lyrics without times move through the page in the song's time.
    pub lyrics_roll: bool,
    /// For how many seconds lyrics stay where a finger scrolled them to,
    /// before they follow the song again.
    pub lyrics_hold: u32,
    /// Lyrics in another language are translated without being asked for.
    pub lyrics_translate: bool,

    /// What songs from servers are fetched as on mobile data. `None`: as on
    /// Wi-Fi.
    pub mobile_format: Option<StreamingFormat>,
    pub mobile_bitrate: u32,

    /// The music stops when headphones come out, starts again when some go in,
    /// and starts when any connect by Bluetooth.
    pub unplug_pauses: bool,
    pub plug_plays: bool,
    pub bluetooth_plays: bool,
    /// What the notification and the lock screen have besides the usual.
    pub notice_cover: bool,
    pub notice_like: bool,
    pub notice_shuffle: bool,
    /// The sleep timer lets the song play to its end.
    pub sleep_finishes: bool,
    /// For how many seconds before it ends the music gets quieter. 0: it does
    /// not.
    pub sleep_fade: u32,

    /// Seconds that all lyrics come later, or earlier below zero; and those
    /// that are added while the sound goes out by Bluetooth, which is late.
    pub lyrics_delay: f32,
    pub lyrics_delay_bluetooth: f32,

    /// The app's own volume in percent, for steps finer than the phone's.
    pub volume: u32,
    /// How long pausing fades the sound out, and going on fades it in.
    pub fade_secs: f32,
    /// Fade around a jump within a song, and out of it when another is put on.
    pub fade_seek: bool,
    pub fade_skip: bool,
    /// Songs that follow each other on an album are joined, not blended.
    pub albums_whole: bool,
    /// Previous begins the song again once it has played for a moment.
    pub previous_restarts: bool,
    pub jump_secs: u32,
    /// The queue goes on with other songs of the library when it ends.
    pub goes_on: bool,
    /// Shuffle picks no song again before all the others were on.
    pub shuffle_once: bool,
    /// How many songs of the queue its page shows before it is asked for all.
    pub queue_shows: usize,
    /// Music begins as soon as the app is started.
    pub plays_on_start: bool,

    /// The music goes on after a call.
    pub call_resumes: bool,
    pub notices: Notices,
    /// Others that play are left to it, and it does not stop for them.
    pub mixes: bool,
    /// The phone's volume at nothing pauses the music.
    pub silence_pauses: bool,
}

impl Default for Own {
    fn default() -> Self {
        Self {
            visual_tall: None,
            visual_strength: 100,
            visual_smoothness: 0,
            visual_size: 100,
            visual_cover: true,
            visual_quality: true,
            visual_hides_after: 5,
            visual_awake: true,
            curves: Vec::new(),
            per_ears: false,
            tuned: Vec::new(),
            mini_buttons: MiniButtons::PlayNext,
            mini_swipe: true,
            cover_swipe: true,
            cover_twice: Twice::Like,
            opens_by_itself: false,
            opens_on: OpensOn::Last,
            keeps_side: false,
            last_side: OpensOn::Player,
            time_left: false,
            hold_seeks: false,
            player_quality: true,
            tap_plays: TapPlays::List,
            row_swipe_right: RowSwipe::Nothing,
            row_swipe_left: RowSwipe::Nothing,
            compact: false,
            row_covers: true,
            albums_as: AlbumsAs::Two,
            track_sort: TrackSort::Added,
            track_sort_back: false,
            album_sort: AlbumSort::Added,
            album_sort_back: false,
            artist_sort: ArtistSort::Name,
            artist_sort_back: false,
            artist_words: true,
            first_tab: Tab::Home,
            hidden_tabs: Vec::new(),
            home_sign: true,
            home_mixes: true,
            lyrics_middle: false,
            lyrics_tap: true,
            lyrics_awake: true,
            lyrics_roll: false,
            lyrics_hold: 4,
            lyrics_translate: false,
            mobile_format: None,
            mobile_bitrate: 128,
            unplug_pauses: true,
            plug_plays: false,
            bluetooth_plays: false,
            notice_cover: true,
            notice_like: true,
            notice_shuffle: false,
            sleep_finishes: true,
            sleep_fade: 0,
            lyrics_delay: 0.,
            lyrics_delay_bluetooth: 0.,
            volume: 100,
            fade_secs: 0.15,
            fade_seek: false,
            fade_skip: false,
            albums_whole: false,
            previous_restarts: true,
            jump_secs: 10,
            goes_on: false,
            shuffle_once: false,
            queue_shows: 20,
            plays_on_start: false,
            call_resumes: true,
            notices: Notices::Quieter,
            mixes: false,
            silence_pauses: false,
        }
    }
}

impl Own {
    pub fn shows_tab(&self, tab: Tab) -> bool {
        tab == Tab::Home || !self.hidden_tabs.contains(&tab)
    }

    /// How the app gets on with others that make a sound.
    pub fn manners(&self) -> Manners {
        Manners { notices: self.notices, mixes: self.mixes, tells_silence: self.silence_pauses }
    }

    /// How many seconds going to another song and jumping within one take, 0
    /// where they are not faded.
    pub fn cuts(&self) -> (f32, f32) {
        let secs = |fades: bool| if fades { self.fade_secs } else { 0. };
        (secs(self.fade_skip), secs(self.fade_seek))
    }

    /// The tab the app opens on, and that Android's Back ends at. Home where
    /// the one that was chosen has been hidden since.
    pub fn opens_at(&self) -> Tab {
        if self.shows_tab(self.first_tab) { self.first_tab } else { Tab::Home }
    }
}

const FILE: &str = "phone.json";

/// Files that are there and could not be read. They may well be whole, so
/// nothing is saved over them while the app runs.
static UNREAD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Remember whether a file could be read.
fn note(path: &Path, read: bool) {
    let mut unread = UNREAD.lock().unwrap_or_else(PoisonError::into_inner);
    unread.retain(|other| other != path);
    if !read {
        unread.push(path.to_path_buf());
    }
}

impl Own {
    /// With them, what to tell of the file where not all of it could be read.
    pub fn load(place: &Place) -> (Self, Option<Unread>) {
        let file = place.config.join(FILE);
        let read = std::fs::read(&file);
        let unread = read.as_ref().is_err_and(|err| err.kind() != ErrorKind::NotFound);
        note(&file, !unread);
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(err) => {
                let unread = unread.then(|| {
                    log::warn!("the phone's own settings could not be read: {err}");
                    Unread { path: file, partly: false, kept: Err(err.to_string()) }
                });
                return (Self::default(), unread);
            }
        };
        let err = match serde_json::from_slice(&bytes) {
            Ok(own) => return (own, None),
            Err(err) => err,
        };
        log::warn!("not all of the phone's own settings could be read: {err}");
        let (own, partly) = Self::as_far_as_it_reads(&bytes);
        let aside = keep::set_aside(&file);
        note(&file, aside.is_some());
        // What could be read takes its place right away, or it would be gone
        // with the next start.
        if let Err(err) = own.save(place) {
            log::warn!("{err:#}");
        }
        (own, Some(Unread { path: file, partly, kept: aside.ok_or_else(|| err.to_string()) }))
    }

    /// Each setting by itself: one that only a later version knows, or that
    /// is damaged, costs no other. And whether any could be read.
    fn as_far_as_it_reads(bytes: &[u8]) -> (Self, bool) {
        let written: Map<String, Value> = serde_json::from_slice(bytes).unwrap_or_default();
        let reads = |name: &String, value: &Value| {
            Self::deserialize(Value::Object(Map::from_iter([(name.clone(), value.clone())]))).is_ok()
        };
        let good: Map<_, _> = written.into_iter().filter(|(name, value)| reads(name, value)).collect();
        let some = !good.is_empty();
        (Self::deserialize(Value::Object(good)).unwrap_or_default(), some)
    }

    pub fn save(&self, place: &Place) -> Result<()> {
        let file = place.config.join(FILE);
        if UNREAD.lock().unwrap_or_else(PoisonError::into_inner).contains(&file) {
            bail!("{} could not be read, so nothing is saved in its place", file.display());
        }
        keep::write(&file, &serde_json::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::keep::tests::place;
    use super::super::sorts::{AlbumSort, ArtistSort, TrackSort};
    use super::{FILE, Notices, OpensOn, Own, Place, RowSwipe, Tab};

    fn load(place: &Place) -> Own {
        Own::load(place).0
    }

    #[test]
    fn one_setting_that_cannot_be_read_costs_no_other() {
        let place = place("own-settings");
        let (file, aside) = (place.config.join(FILE), place.config.join("phone.json.broken"));
        assert_eq!(load(&place), Own::default());
        assert!(!file.exists(), "there is none to begin with");

        let odd = r#"{"first_tab": "radio", "jump_secs": 30, "notices": "pause", "sleep_fade": -1, "later": {}}"#;
        std::fs::write(&file, odd).unwrap();
        let own = load(&place);
        assert_eq!(own, Own { jump_secs: 30, notices: Notices::Pause, ..Own::default() });
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), odd);
        assert_eq!(load(&place), own, "also with the next start");
        assert!(!place.config.join("phone.json.broken-2").exists(), "and it is whole by then");

        for damaged in [&b"{\"jump_secs\": 30"[..], b"null", b"", b"{\"jump_secs\": 30, \"\xff\": 1}"] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(load(&place), Own::default());
        }
        assert!(place.config.join("phone.json.broken-5").exists());

        // One that is there and cannot be read is left alone.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(load(&place), Own::default());
        assert!(own.save(&place).unwrap_err().to_string().ends_with("could not be read, so nothing is saved in its place"));
        assert!(file.is_dir());
        let other = super::super::keep::tests::place("own-settings-other");
        own.save(&other).expect("only the file that could not be read is left alone");
        let _ = std::fs::remove_dir_all(other.home);
        std::fs::remove_dir(&file).unwrap();
        load(&place);
        own.save(&place).unwrap();
        assert_eq!(load(&place), own);
        let _ = std::fs::remove_dir_all(place.home);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_told_of() {
        let place = place("own-told");
        let (file, aside) = (place.config.join(FILE), place.config.join("phone.json.broken"));
        assert_eq!(Own::load(&place).1, None, "there is none to begin with");
        std::fs::write(&file, r#"{"first_tab": "radio", "jump_secs": 30}"#).unwrap();
        let told = Own::load(&place).1.expect("one of its settings is odd");
        assert_eq!((told.partly, told.kept, &told.path), (true, Ok(aside), &file));
        assert_eq!(Own::load(&place).1, None, "and once");
        std::fs::write(&file, "{").unwrap();
        assert!(Own::load(&place).1.is_some_and(|told| !told.partly && told.kept.is_ok()));
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(Own::load(&place).1.is_some_and(|told| told.kept.is_err()), "it stays where it is");
        let _ = std::fs::remove_dir_all(place.home);
    }

    #[test]
    fn a_file_from_before_keeps_what_it_says() {
        let own: Own = serde_json::from_str(r#"{"visual_size": 80, "first_tab": "library"}"#).unwrap();
        assert_eq!((own.visual_size, own.first_tab), (80, Tab::Library));
        assert_eq!(Own { visual_size: 100, first_tab: Tab::Home, ..own }, Own::default());
    }

    #[test]
    fn what_came_later_begins_as_it_was_before_and_is_kept() {
        let own: Own = serde_json::from_str("{}").unwrap();
        assert_eq!((own.artist_words, own.lyrics_roll, own.lyrics_hold, own.sleep_fade), (true, false, 4, 0));
        let other = Own { artist_words: false, lyrics_roll: true, lyrics_hold: 15, sleep_fade: 300, ..own };
        assert_eq!(serde_json::from_str::<Own>(&serde_json::to_string(&other).unwrap()).unwrap(), other);
    }

    #[test]
    fn the_player_is_as_it_was_until_it_is_set_otherwise() {
        let own: Own = serde_json::from_str("{}").unwrap();
        assert_eq!((own.time_left, own.hold_seeks, own.keeps_side, own.last_side), (false, false, false, OpensOn::Player));
        let other = Own { time_left: true, hold_seeks: true, keeps_side: true, last_side: OpensOn::Lyrics, ..own };
        assert_eq!(serde_json::from_str::<Own>(&serde_json::to_string(&other).unwrap()).unwrap(), other);
        let (own, _) = Own::as_far_as_it_reads(br#"{"keeps_side": true, "last_side": "credits"}"#);
        assert_eq!((own.keeps_side, own.last_side), (true, OpensOn::Player), "a page there is no more");
    }

    #[test]
    fn the_orders_of_the_library_are_kept_as_words() {
        let place = place("own-orders");
        let own = Own {
            track_sort: TrackSort::Played,
            track_sort_back: true,
            album_sort: AlbumSort::Songs,
            artist_sort: ArtistSort::Added,
            artist_sort_back: true,
            ..Own::default()
        };
        own.save(&place).unwrap();
        assert_eq!(load(&place), own);
        let file = place.config.join(FILE);
        let kept = std::fs::read_to_string(&file).unwrap();
        assert!(kept.contains(r#""track_sort": "played""#) && kept.contains(r#""album_sort": "songs""#), "{kept}");

        // One of a later version, and one that only albums have.
        std::fs::write(&file, r#"{"album_sort": "mood", "track_sort": "songs", "artist_sort": "songs"}"#).unwrap();
        assert_eq!(load(&place), Own { artist_sort: ArtistSort::Songs, ..Own::default() });
        let _ = std::fs::remove_dir_all(place.home);
    }

    #[test]
    fn skips_and_jumps_fade_only_where_that_is_asked_for() {
        let own: Own = serde_json::from_str(r#"{"fade_secs": 0.3}"#).unwrap();
        assert_eq!((own.fade_skip, own.cuts()), (false, (0., 0.)));
        let skips = Own { fade_skip: true, ..own };
        assert_eq!(skips.cuts(), (0.3, 0.));
        assert_eq!(serde_json::from_str::<Own>(&serde_json::to_string(&skips).unwrap()).unwrap(), skips);
        // As it was set before there were faded skips.
        let jumps: Own = serde_json::from_str(r#"{"fade_secs": 0.3, "fade_seek": true}"#).unwrap();
        assert_eq!(jumps.cuts(), (0., 0.3));
    }

    #[test]
    fn shuffle_picks_by_chance_alone_until_it_is_set_otherwise() {
        let own: Own = serde_json::from_str(r#"{"goes_on": true}"#).unwrap();
        assert!(!own.shuffle_once);
        let once = Own { shuffle_once: true, ..own };
        assert_eq!(serde_json::from_str::<Own>(&serde_json::to_string(&once).unwrap()).unwrap(), once);
    }

    #[test]
    fn a_song_in_a_list_cannot_be_swiped_until_that_is_set() {
        let own: Own = serde_json::from_str(r#"{"tap_plays": "one"}"#).unwrap();
        assert_eq!([own.row_swipe_right, own.row_swipe_left], [RowSwipe::Nothing; 2]);
        let set: Own = serde_json::from_str(r#"{"row_swipe_right": "play_next", "row_swipe_left": "playlist"}"#).unwrap();
        assert_eq!([set.row_swipe_right, set.row_swipe_left], [RowSwipe::PlayNext, RowSwipe::Playlist]);
        assert_eq!(serde_json::from_str::<Own>(&serde_json::to_string(&set).unwrap()).unwrap(), set);
    }

    #[test]
    fn home_cannot_be_hidden() {
        let own = Own { hidden_tabs: vec![Tab::Home, Tab::Search], ..Own::default() };
        assert_eq!([Tab::Home, Tab::Library, Tab::Search].map(|tab| own.shows_tab(tab)), [true, true, false]);
        assert_eq!(Own { first_tab: Tab::Library, ..own.clone() }.opens_at(), Tab::Library);
        assert_eq!(Own { first_tab: Tab::Search, ..own }.opens_at(), Tab::Home);
    }
}

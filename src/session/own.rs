//! Settings that only the phone has. The ones it shares with the desktop app
//! are the engine's `Settings`.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use symphh_engine::config::StreamingFormat;

use super::away::Tuned;
use super::keep;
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
}

/// What the big player shows when it comes up.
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
    /// The format and bitrate stand over the cover.
    pub player_quality: bool,
    pub tap_plays: TapPlays,

    /// Rows in lists are lower, so that more of them fit.
    pub compact: bool,
    pub row_covers: bool,
    pub albums_as: AlbumsAs,
    /// The tab the app opens on, and those that are not shown. Home always
    /// is: the way to the settings is there.
    pub first_tab: Tab,
    pub hidden_tabs: Vec<Tab>,

    /// Lyrics stand in the middle, not at the left.
    pub lyrics_middle: bool,
    /// A tap on a line goes to where it is sung.
    pub lyrics_tap: bool,
    pub lyrics_awake: bool,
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
            player_quality: true,
            tap_plays: TapPlays::List,
            compact: false,
            row_covers: true,
            albums_as: AlbumsAs::Two,
            first_tab: Tab::Home,
            hidden_tabs: Vec::new(),
            lyrics_middle: false,
            lyrics_tap: true,
            lyrics_awake: true,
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
        }
    }
}

impl Own {
    pub fn shows_tab(&self, tab: Tab) -> bool {
        tab == Tab::Home || !self.hidden_tabs.contains(&tab)
    }

    /// The tab the app opens on, and that Android's Back ends at. Home where
    /// the one that was chosen has been hidden since.
    pub fn opens_at(&self) -> Tab {
        if self.shows_tab(self.first_tab) { self.first_tab } else { Tab::Home }
    }
}

const FILE: &str = "phone.json";

impl Own {
    pub fn load(place: &Place) -> Self {
        let file = place.config.join(FILE);
        let Ok(text) = std::fs::read_to_string(&file) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|err| {
            log::warn!("the phone's own settings could not be read: {err}");
            keep::set_aside(&file);
            Self::default()
        })
    }

    pub fn save(&self, place: &Place) -> Result<()> {
        keep::write(&place.config.join(FILE), &serde_json::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::{Own, Tab};

    #[test]
    fn a_file_from_before_keeps_what_it_says() {
        let own: Own = serde_json::from_str(r#"{"visual_size": 80, "first_tab": "library"}"#).unwrap();
        assert_eq!((own.visual_size, own.first_tab), (80, Tab::Library));
        assert_eq!(Own { visual_size: 100, first_tab: Tab::Home, ..own }, Own::default());
    }

    #[test]
    fn home_cannot_be_hidden() {
        let own = Own { hidden_tabs: vec![Tab::Home, Tab::Search], ..Own::default() };
        assert_eq!([Tab::Home, Tab::Library, Tab::Search].map(|tab| own.shows_tab(tab)), [true, true, false]);
        assert_eq!(Own { first_tab: Tab::Library, ..own.clone() }.opens_at(), Tab::Library);
        assert_eq!(Own { first_tab: Tab::Search, ..own }.opens_at(), Tab::Home);
    }
}

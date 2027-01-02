//! What the app knows and does, whatever is on the screen: the sources and
//! the library made of them, the queue and the sound, likes and playlists,
//! lyrics, settings, colours.
//!
//! The screens read its fields, and change things only by its methods, which
//! notify whoever watches it. It draws nothing and goes on working while the
//! phone is locked: a timer of its own moves it from song to song.
//!
//! The rules are the desktop app's. Where a phone differs, it says so.

mod along;
pub mod away;
mod backup;
mod equal;
mod forms;
mod keep;
pub mod own;
mod play;
mod shelf;
mod standing;
mod together;
mod words;

pub use along::{Lost, shortened};
pub use away::Sleep;
pub use together::NoGroups;
pub use own::{AlbumsAs, Curve, MiniButtons, Notices, OpensOn, TapPlays, Tab, Twice};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui_kit::*;
use symphh_engine::config::{self, Collections, Repeat, Settings, SourceConfig, SourceKind};
use symphh_engine::dictionary::Dictionary;
use symphh_engine::history::History;
use symphh_engine::library::{Library, LyricLine, LyricsTiming, SourceArtist, Track, TrackKey};
use symphh_engine::romanize::Ruby;
use symphh_engine::scrobble::{Listening, Reporter};
use symphh_engine::sources::subsonic::PlaylistInfo;
use symphh_engine::sources::{self, Conversion, Waiting};

use crate::deck::Deck;
use crate::look::material::{self, Rgb};
use crate::look::parts;
use crate::look::scene::Style;
use crate::order::Dice;
use crate::phone;
use crate::place::Place;

/// The id of the source for the music kept on the phone itself.
pub const PHONE_MUSIC: &str = "phone-music";

/// How a source's last reading went.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Syncing,
    Ready,
    /// Why it could not be read. Songs known from before are still shown.
    Failed(String),
}

/// Lyrics of the playing song.
pub enum Lyrics {
    /// Not asked for: call `want_lyrics` when they are to be shown.
    Unloaded,
    Loading,
    Ready(Vec<LyricLine>),
    Missing,
    /// They could not be asked for, so whether there are any is not known.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Translation {
    /// Not asked for.
    None,
    Working,
    /// A machine's.
    Done,
    /// Real English lyrics of the song.
    FromLyrics,
    /// The service's free allowance for the day ran out part-way.
    CutShort,
    Failed,
}

/// The playlists one server keeps, as far as it has told.
#[derive(Default)]
pub struct ServerPlaylists {
    pub lists: Vec<PlaylistInfo>,
    /// Why the list could not be loaded the last time.
    pub error: Option<String>,
    /// The songs last fetched, by playlist id, in the server's order.
    pub songs: HashMap<String, Vec<TrackKey>>,
}

/// A dictionary on its way to the phone, or one that did not make it.
pub struct Download {
    pub running: bool,
    pub failed: Option<String>,
    got: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

impl Download {
    /// How much of it is here, 0.0 to 1.0.
    pub fn part(&self, dictionary: Dictionary) -> f32 {
        (self.got.load(Ordering::Relaxed) as f32 / dictionary.pin().bytes.max(1) as f32).clamp(0., 1.)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackSort {
    Added,
    Title,
    Artist,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlbumSort {
    Added,
    Title,
    Artist,
}

/// What a search found, as places in the library.
#[derive(Default)]
pub struct Found {
    pub tracks: Vec<usize>,
    pub albums: Vec<usize>,
    pub artists: Vec<usize>,
}

/// A line for the person holding the phone, shown for a few seconds.
#[derive(Clone)]
pub struct Notice {
    pub text: SharedString,
    pub since: Instant,
}

pub struct Session {
    pub place: Place,
    pub settings: Settings,
    /// The settings only the phone has.
    pub own: own::Own,
    /// Both as they were last written down.
    written: (Settings, own::Own),
    pub notice: Option<Notice>,

    // Sources and what is in them.
    pub sources: Vec<SourceConfig>,
    pub status: HashMap<String, Status>,
    pub library: Library,
    /// Goes up whenever places in the library may have changed.
    pub library_rev: u64,
    /// The sources the library was last made of, by their ids.
    shown: Vec<String>,
    /// Goes up whenever another source is shown in place of what was before.
    pub shown_rev: u64,
    pub collections: Collections,
    pub playlists: HashMap<String, ServerPlaylists>,
    /// Whether a sign-in to a new server is under way, and how the last failed.
    pub connecting: bool,
    pub connect_error: Option<String>,
    /// How much disk the songs kept from servers take, once it was counted.
    pub cache_used: Option<u64>,
    synced: HashMap<String, Vec<Track>>,
    /// The sources that were read since the app was started. Until then what
    /// is `synced` is what was kept from the last time.
    read: HashSet<String>,
    /// Songs only a server's playlist has brought in, of libraries left out.
    aside: HashMap<String, Vec<Track>>,
    artist_pictures: HashMap<String, Vec<SourceArtist>>,
    downloading: HashSet<PathBuf>,
    fetching: HashSet<String>,
    cover_epoch: u64,
    history: History,
    /// Goes up with every song that counts as played.
    pub history_rev: u64,

    // The queue and the sound.
    pub queue: Vec<Track>,
    /// Goes up whenever the queue's songs or their order change.
    pub queue_rev: u64,
    /// Goes up when the queue is to be written down for its covers alone. For
    /// everything else it is the same queue as before.
    covers_rev: u64,
    /// Whether the queue has covers that it was not written down with.
    covers_unkept: bool,
    /// The place in the queue of the song that is on.
    pub at: usize,
    /// Goes up with every song that is put on.
    pub song_no: u64,
    pub playing: bool,
    /// The song is still being fetched.
    pub loading: bool,
    pub shuffle: bool,
    deck: Deck,
    elapsed: f32,
    next_up: Option<usize>,
    preloaded: Option<(TrackKey, Option<Conversion>, sources::Fetched)>,
    preloading: Option<(TrackKey, Option<Conversion>)>,
    /// The fetching of the song that is on, and of the one to follow, while
    /// they are waited for. Without these they are given up.
    waiting: Option<Waiting>,
    waiting_next: Option<Waiting>,
    /// When the song that is on was put on, and whether that was right after
    /// another one: somebody is pressing "next" again and again.
    put_on_at: Option<Instant>,
    hurried: bool,
    /// A song has been handed to the player to follow without a gap. Inside,
    /// what holds it, where it is from a server.
    lined_up: Option<Option<sources::Song>>,
    /// Whether the player holds the song that is on, so that Play goes on with
    /// it and does not have to fetch it first.
    on_deck: bool,
    arrived: HashMap<TrackKey, sources::Arrived>,
    unconvertible: HashSet<TrackKey>,
    /// What holds the playing song, where it is from a server.
    playing_song: Option<sources::Song>,
    /// Whether that is still on its way while it plays.
    coming: bool,
    /// How much of it the seek bar shows as here, in steps.
    shown_loaded: u16,
    /// Where the song was asked for again, after it had broken off there.
    taken_up: Option<f32>,
    /// Since when a song that is to sound has been waited for.
    silent_since: Option<Instant>,
    /// Whether that has taken long enough to say so.
    waits: bool,
    /// Where to take a song up again, from the last time the app was open.
    resume_at: Option<f32>,
    listening: Option<Listening>,
    reporter: Reporter,
    told: Instant,
    /// The app is being closed, and the song's server knows.
    closed: bool,
    /// Another app or a call took the sound, and it was playing.
    interrupted: bool,
    hearing: away::Hearing,
    sleep: Sleep,
    /// The network is mobile data, or another that is paid for by the megabyte.
    metered: bool,
    /// Paused while the song was still being fetched: it is not to start when
    /// it comes.
    held: bool,
    /// The song came in its turn; nobody asked for it.
    on_its_own: bool,
    /// How many songs in a row could not be played.
    failed: u32,
    dice: Dice,
    /// Who else listens, and who of them is listened along with. Then the
    /// queue is their song, and one's own is in here.
    company: along::Company,
    /// The groups there are on one's servers, and the one one is in. Then the
    /// queue is the group's, and one's own is in here.
    circle: together::Circle,
    /// The queue and the place in it as they were last written down.
    saved: (u64, Option<keep::Bookmark>),

    // The words of the playing song.
    pub lyrics: Lyrics,
    /// A reading in Latin letters for each line that needs one.
    pub readings: Vec<Option<String>>,
    /// Each Japanese line in pieces, with the readings of its kanji.
    pub ruby: Vec<Option<Vec<Ruby>>>,
    pub english: Vec<Option<String>>,
    pub translation: Translation,
    pub show_english: bool,
    pub lyric_timing: LyricsTiming,
    /// Whether they were found online, and are not the song's own.
    lyrics_online: Option<bool>,
    /// Goes up when the lines on the screen change: others, or taller ones.
    pub lyrics_rev: u64,
    language: Option<&'static str>,

    pub dictionaries: HashMap<Dictionary, Download>,
    removals: Vec<Dictionary>,
    reader_asked: u64,

    /// The main colours of the playing song's cover.
    pub cover_colours: Vec<Rgb>,
    pub cover_accent: Option<Rgb>,
    scheme_cover: Option<PathBuf>,
}

impl Session {
    /// Read what was kept, show it, and ask the sources what is new.
    pub fn start(place: Place, cx: &mut Context<Self>) -> Self {
        // An iPhone moves an app's files to a folder of another name with
        // each update. Before anything kept is read.
        keep::follow_home(&place);
        let settings = first_settings(&place);
        let (sources, mut notice) = match config::load_sources() {
            Ok(sources) => (sources, None),
            Err(err) => {
                keep::set_aside(&place.config.join("sources.json"));
                (Vec::new(), Some(format!("Your sources could not be read: {err:#}")))
            }
        };
        let collections = config::load_collections().unwrap_or_else(|err| {
            // Saving over a file that could not be read would lose it.
            keep::set_aside(&place.config.join("collections.json"));
            notice = Some(format!("Your likes and playlists could not be read: {err:#}"));
            Collections::default()
        });
        let own = own::Own::load(&place);
        let playback = &settings.playback;
        let volume = own.volume as f32 / 100.;
        let deck = Deck::start(playback.effects.clone(), playback.speed, playback.keep_pitch, volume);
        parts::set_rows(own.compact, own.row_covers);
        phone::set_scale(settings.interface_scale());
        let mut this = Self {
            place,
            written: (settings.clone(), own.clone()),
            own,
            notice: None,
            sources,
            status: HashMap::new(),
            library: Library::default(),
            library_rev: 0,
            shown: Vec::new(),
            shown_rev: 0,
            collections,
            playlists: HashMap::new(),
            connecting: false,
            connect_error: None,
            cache_used: None,
            synced: HashMap::new(),
            read: HashSet::new(),
            aside: HashMap::new(),
            artist_pictures: HashMap::new(),
            downloading: HashSet::new(),
            fetching: HashSet::new(),
            cover_epoch: 0,
            history: config::load_history(),
            history_rev: 0,
            queue: Vec::new(),
            queue_rev: 0,
            covers_rev: 0,
            covers_unkept: false,
            at: 0,
            song_no: 0,
            playing: false,
            loading: false,
            shuffle: false,
            deck,
            elapsed: 0.,
            next_up: None,
            preloaded: None,
            preloading: None,
            waiting: None,
            waiting_next: None,
            put_on_at: None,
            hurried: false,
            lined_up: None,
            on_deck: false,
            arrived: HashMap::new(),
            unconvertible: HashSet::new(),
            playing_song: None,
            coming: false,
            shown_loaded: 0,
            taken_up: None,
            silent_since: None,
            waits: false,
            resume_at: None,
            listening: None,
            reporter: Reporter::start(),
            told: Instant::now(),
            closed: false,
            interrupted: false,
            hearing: Default::default(),
            sleep: Sleep::Never,
            metered: false,
            held: false,
            on_its_own: false,
            failed: 0,
            dice: Dice::new(),
            company: Default::default(),
            circle: Default::default(),
            saved: (0, None),
            lyrics: Lyrics::Unloaded,
            readings: Vec::new(),
            ruby: Vec::new(),
            english: Vec::new(),
            translation: Translation::None,
            show_english: true,
            lyric_timing: LyricsTiming::default(),
            lyrics_online: None,
            lyrics_rev: 0,
            language: None,
            dictionaries: HashMap::new(),
            removals: Vec::new(),
            reader_asked: 0,
            cover_colours: Vec::new(),
            cover_accent: None,
            scheme_cover: None,
            settings,
        };
        if let Some(text) = notice {
            this.say(text, cx);
        }
        this.restore_queue(cx);
        this.recall_library(cx);
        for source in this.shown_sources().cloned().collect::<Vec<_>>() {
            this.sync(source, cx);
        }
        this.start_dictionaries(cx);
        this.watch_phone(cx);
        phone::set_manners(this.own.manners());
        if this.own.plays_on_start {
            this.set_playing(true, cx);
        }

        // The app is closed for good. Whether its screen goes first, and this
        // with it, is not the same everywhere.
        cx.on_app_quit(|this, _| {
            this.close();
            async {}
        })
        .detach();
        cx.on_release(|this, _| this.close()).detach();

        // Ten times a second: from one song to the next, and keeping track.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// Tell the person something. The latest takes the place of the one before.
    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        log::info!("shown: {text}");
        self.notice = Some(Notice { text, since: Instant::now() });
        cx.notify();
    }

    pub fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    /// Change settings, save them, and let what hangs on them follow.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.try_settings(change, cx);
        self.write_settings(cx);
    }

    /// The same for those only the phone has.
    pub fn change_own(&mut self, change: impl FnOnce(&mut own::Own), cx: &mut Context<Self>) {
        self.try_own(change, cx);
        self.write_settings(cx);
    }

    /// Change settings without saving them yet, while a finger is still
    /// moving. `write_settings` once it is lifted.
    pub fn try_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        let now = &self.settings;
        if now.theme != before.theme || now.color_style != before.color_style || now.cover_color != before.cover_color || now.palette != before.palette {
            self.scheme_cover = None;
            self.update_scheme(cx);
        }
        if self.settings.playback != before.playback {
            self.playback_changed(&before.playback, cx);
        }
        if self.settings.interface_size != before.interface_size {
            phone::set_scale(self.settings.interface_scale());
        }
        if self.settings.song_cache_mb < before.song_cache_mb {
            let (limit, keep) = (self.settings.song_cache_mb, self.songs_in_use());
            cx.background_executor().spawn(async move { sources::shrink_song_cache(limit, &keep) }).detach();
        }
        if self.settings.auto_fetch && !before.auto_fetch {
            self.fetch_online_covers(cx);
        }
        if self.settings.several_sources != before.several_sources || self.settings.shown_source != before.shown_source {
            self.show_anew(cx);
        }
        cx.notify();
    }

    pub fn try_own(&mut self, change: impl FnOnce(&mut own::Own), cx: &mut Context<Self>) {
        let before = self.own.manners();
        change(&mut self.own);
        if self.own.manners() != before {
            phone::set_manners(self.own.manners());
        }
        parts::set_rows(self.own.compact, self.own.row_covers);
        // Its buttons and its picture are among them.
        self.publish();
        cx.notify();
    }

    /// Show one of the visualiser's styles.
    pub fn show_style(&mut self, style: Style, cx: &mut Context<Self>) {
        match style {
            Style::Own(tall) => self.try_own(|own| own.visual_tall = Some(tall), cx),
            Style::Shared(style) => {
                self.try_own(|own| own.visual_tall = None, cx);
                self.try_settings(|settings| settings.visualizer = style, cx);
            }
        }
        self.write_settings(cx);
    }

    /// Save what was changed since the last time.
    pub fn write_settings(&mut self, cx: &mut Context<Self>) {
        let mut wrong = None;
        if self.settings != self.written.0 {
            wrong = config::save_settings(&self.settings).err();
            self.written.0 = self.settings.clone();
        }
        if self.own != self.written.1 {
            wrong = self.own.save(&self.place).err().or(wrong);
            self.written.1 = self.own.clone();
        }
        if let Some(err) = wrong {
            self.say(format!("Your settings could not be saved: {err:#}"), cx);
        }
    }

    /// Take the app's colours from the playing song's cover, if that is on,
    /// and the cover's main colours for the seek bar and the visualiser.
    fn update_scheme(&mut self, cx: &mut Context<Self>) {
        let cover = self.current().and_then(|track| track.cover.clone()).filter(|cover| cover.exists());
        let settings = &self.settings;
        if cover.is_none() || !settings.cover_color {
            material::set_source(settings.palette, settings.color_style, settings.theme, None, cx);
            cx.notify();
        }
        let Some(path) = cover else {
            self.scheme_cover = None;
            self.cover_colours.clear();
            self.cover_accent = None;
            return;
        };
        if self.scheme_cover.as_ref() == Some(&path) {
            return;
        }
        self.scheme_cover = Some(path.clone());
        let task = cx.background_executor().spawn({
            let path = path.clone();
            async move { material::colours_from_image(&path) }
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |this, cx| {
                // Another song's cover may have taken over meanwhile.
                if this.scheme_cover.as_ref() != Some(&path) {
                    return;
                }
                let settings = this.settings.clone();
                this.cover_accent = found.as_ref().map(|(accent, _)| Rgb::from_u32(*accent));
                let (source, colours) = found.unwrap_or((settings.palette, Vec::new()));
                this.cover_colours = colours;
                if settings.cover_color {
                    material::set_source(source, settings.color_style, settings.theme, None, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Listen to the lock screen, the headset's button and calls.
    fn watch_phone(&mut self, cx: &mut Context<Self>) {
        let (events, mut heard) = futures::channel::mpsc::unbounded();
        phone::start(events);
        cx.spawn(async move |this, cx| {
            while let Some(event) = heard.next().await {
                if this.update(cx, |this, cx| this.heard(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn heard(&mut self, event: phone::Event, cx: &mut Context<Self>) {
        use phone::Event;
        match event {
            Event::Play => self.set_playing(true, cx),
            Event::Pause => self.set_playing(false, cx),
            Event::Toggle => self.toggle(cx),
            Event::Next => self.next(cx),
            Event::Previous => self.previous(cx),
            Event::SeekTo(secs) => self.seek(secs, cx),
            // In each of these the phone has stopped the output, and it has to
            // be opened again before anything else is asked of it. The deck
            // does so with the next play: at once it would take the sound from
            // whoever has it now.
            Event::InterruptionBegan => {
                self.interrupted |= self.is_going() || self.company.goes_along() || self.sits_out();
                self.halt(cx);
                self.deck.output_stopped();
            }
            Event::InterruptionEnded { resume } => {
                // Whether to go on by itself is the system's to say: not
                // after another music app was started on purpose, say.
                if std::mem::take(&mut self.interrupted) && resume && self.own.call_resumes {
                    self.go_on(cx);
                }
            }
            Event::OutputGone => self.ears_went(cx),
            Event::OutputChanged => {
                self.interrupted = false;
                self.halt(cx);
                self.deck.output_stopped();
            }
            Event::Headphones(ears) => self.ears_are(ears, cx),
            Event::Metered(on) => {
                self.metered = on;
                // What is here or on its way in the other quality will do.
                self.plan_next(cx);
                cx.notify();
            }
            Event::Like => {
                if let Some(key) = self.current().map(Track::key) {
                    self.toggle_like(key, cx);
                }
            }
            Event::Shuffle => self.toggle_shuffle(cx),
            Event::Silent(silent) => self.silence(silent, cx),
        }
    }

    /// The app is on the screen again: music may have been put on the phone,
    /// and a server that was out of reach may be there now.
    pub fn came_back(&mut self, cx: &mut Context<Self>) {
        self.looked_at_again();
        let again: Vec<SourceConfig> = self
            .shown_sources()
            .filter(|source| {
                matches!(source.kind, SourceKind::Local { .. }) || matches!(self.status.get(&source.id), Some(Status::Failed(_)))
            })
            .cloned()
            .collect();
        // The phone's music is read again too, once it is shown.
        let local = |id: &String| self.sources.iter().any(|source| source.id == *id && matches!(source.kind, SourceKind::Local { .. }));
        self.read.retain(|id| self.shown.contains(id) || !local(id));
        for source in again {
            self.sync(source, cx);
        }
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// A number below this one, by chance.
    pub fn roll(&mut self, below: usize) -> usize {
        self.dice.below(below)
    }

    /// What is repeated: in a group, what is for all.
    pub fn repeat(&self) -> Repeat {
        self.group().map_or(self.settings.playback.repeat, |group| group.repeat())
    }

    /// Whether the queue is shuffled, one's own or the group's.
    pub fn is_shuffled(&self) -> bool {
        self.group().map_or(self.shuffle, |group| group.is_shuffled())
    }
}

/// The settings kept, or a phone's own to begin with: songs from servers are
/// kept on it after playing, since the network comes and goes.
/// An error as the person is told it. The engine ends some with what the
/// network library said ("io: Connection refused (os error 111)"), which is
/// for the log.
pub(crate) fn plainly(error: &str) -> String {
    let cut = ["Could not reach ", "Reading the reply from ", "Download from "]
        .iter()
        .find_map(|start| Some(error.find(start)? + start.len()))
        .and_then(|from| Some(from + error[from..].find(": ")?));
    match cut {
        Some(at) => format!("{}.", &error[..at]),
        None => error.to_string(),
    }
}

fn first_settings(place: &Place) -> Settings {
    let file = place.config.join("settings.json");
    if let Ok(text) = std::fs::read_to_string(&file) {
        // The engine takes one it cannot read for none, and the next change
        // would be written over it.
        if serde_json::from_str::<Settings>(&text).is_ok() {
            return config::load_settings();
        }
        log::warn!("the settings could not be read, and are as at first");
        keep::set_aside(&file);
    }
    Settings { song_cache: true, song_cache_mb: 2048, ..Settings::default() }
}

#[cfg(test)]
mod tests {
    use super::plainly;

    #[test]
    fn what_the_network_library_said_is_left_out() {
        let said = [
            "Could not reach http://10.0.0.2:4533: io: Connection refused (os error 111)",
            "“Burn”: Download from https://a.example failed: timeout: global",
            "Wrong username or password.",
            "Server error: down for repairs",
        ];
        let told = [
            "Could not reach http://10.0.0.2:4533.",
            "“Burn”: Download from https://a.example failed.",
            "Wrong username or password.",
            "Server error: down for repairs",
        ];
        assert_eq!(said.map(plainly), told);
    }
}

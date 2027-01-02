//! What the app knows and does, whatever is on the screen: the sources and
//! the library made of them, the queue and the sound, likes and playlists,
//! lyrics, settings, colours.
//!
//! The screens read its fields, and change things only by its methods, which
//! notify whoever watches it. It draws nothing and goes on working while the
//! phone is locked: a timer of its own moves it from song to song.
//!
//! The rules are the desktop app's. Where a phone differs, it says so.

mod abouts;
mod along;
pub mod away;
mod backup;
mod equal;
mod forms;
mod keep;
pub mod own;
mod play;
mod playlists;
mod queue;
mod shelf;
pub mod sorts;
mod standing;
mod wind;
mod words;

pub use abouts::About;
pub use along::shortened;
pub use away::Sleep;
pub use own::{AlbumsAs, Curve, MiniButtons, Notices, OpensOn, Own, RowSwipe, TapPlays, Tab, Twice};
use playlists::Undo;
pub use queue::Entry;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui_kit::*;
use symphh_engine::config::{self, Collections, Repeat, Settings, SourceConfig, SourceKind, Unread};
use symphh_engine::dictionary::Dictionary;
use symphh_engine::history::History;
use symphh_engine::library::{Library, LyricLine, LyricsTiming, SourceArtist, Track, TrackKey};
use symphh_engine::romanize::Ruby;
use symphh_engine::scrobble::{Listening, Reporter};
use symphh_engine::sources::subsonic::{PlaylistInfo, ServerLibrary};
use symphh_engine::sources::{self, Conversion, Waiting};

use crate::deck::Deck;
use crate::heard::{EntryId, Heard};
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

/// A line for the person holding the phone, shown for a few seconds.
#[derive(Clone)]
pub struct Notice {
    pub text: SharedString,
    pub since: Instant,
    /// What the button beside it brings back.
    pub undo: Option<Undo>,
}

pub struct Session {
    pub place: Place,
    pub settings: Settings,
    /// The settings only the phone has.
    pub own: own::Own,
    /// Both as they were last written down.
    written: (Settings, own::Own),
    pub notice: Option<Notice>,
    /// News that waits until a line with Undo is gone.
    news: Option<SharedString>,

    // Sources and what is in them.
    pub sources: Vec<SourceConfig>,
    pub status: HashMap<String, Status>,
    pub library: Library,
    /// Goes up whenever places in the library may have changed.
    pub library_rev: u64,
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
    /// When each was last read, in seconds since 1970, also in an earlier run.
    read_at: HashMap<String, i64>,
    /// The libraries of each server that was asked for them, or why it could
    /// not say.
    pub libraries: HashMap<String, Result<Vec<ServerLibrary>, String>>,
    /// Servers of which other libraries were chosen, until they were read
    /// again. What is known of them is as it was before.
    chosen: HashSet<String>,
    /// Songs only a server's playlist has brought in, of libraries left out.
    aside: HashMap<String, Vec<Track>>,
    artist_pictures: HashMap<String, Vec<SourceArtist>>,
    abouts: abouts::Abouts,
    downloading: HashSet<PathBuf>,
    fetching: HashSet<String>,
    cover_epoch: u64,
    history: History,
    /// Goes up with every song that counts as played.
    pub history_rev: u64,

    // The queue and the sound.
    pub queue: Vec<Entry>,
    /// Goes up whenever the queue's songs or their order change.
    pub queue_rev: u64,
    /// The place in the queue of the song that is on.
    pub at: usize,
    /// How many songs right behind it were asked for with Play next. Those
    /// come before any that chance picks.
    asked: usize,
    /// What shuffle had on. Left as it is while somebody else chooses.
    heard: Heard,
    /// The song of a library left out that was on then, and one that was lined
    /// up. Each plays to its end, and goes from the queue once another is on.
    leaves: Vec<(EntryId, TrackKey)>,
    /// Goes up with every song that is put on.
    pub song_no: u64,
    pub playing: bool,
    /// The song is still being fetched.
    pub loading: bool,
    pub shuffle: bool,
    deck: Deck,
    elapsed: f32,
    next_up: Option<usize>,
    /// That one would not open when it was to be lined up.
    next_failed: bool,
    /// Whether the song that is on was heard as a part of its album when it
    /// came, by which it may be levelled, and the same for the one lined up.
    in_order: bool,
    next_in_order: bool,
    /// Previous or Next is held.
    wind: Option<wind::Wind>,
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
    /// Until when the song before this one fades out.
    fades_until: Option<Instant>,
    /// When the song that is on is first heard, where that is after such a
    /// fade. Its server is told of it then.
    sounds_at: Option<Instant>,
    /// The app is being closed, and the song's server knows.
    closed: bool,
    /// Another app or a call took the sound, and it was playing.
    interrupted: bool,
    hearing: away::Hearing,
    sleep: Sleep,
    nightfall: away::Nightfall,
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
    pub lyrics_online: Option<bool>,
    /// Whether the song has lyrics of its own, also while others show.
    pub lyrics_own: bool,
    asking: words::Asking,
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
        let mut wrong = Vec::new();
        let sources = config::load_sources().unwrap_or_else(|err| {
            wrong.push(not_loaded("sources", &err));
            Vec::new()
        });
        let collections = config::load_collections().unwrap_or_else(|err| {
            wrong.push(not_loaded("likes and playlists", &err));
            Collections::default()
        });
        let (own, own_unread) = own::Own::load(&place);
        let playback = &settings.playback;
        let volume = own.volume as f32 / 100.;
        let (speed, keep_pitch, key) = (playback.speed, playback.keep_pitch, playback.semitones);
        let deck = Deck::start(playback.effects.clone(), speed, keep_pitch, key, volume, own.cuts());
        parts::set_rows(own.compact, own.row_covers);
        phone::set_scale(settings.interface_scale());
        let mut this = Self {
            place,
            written: (settings.clone(), own.clone()),
            own,
            notice: None,
            news: None,
            sources,
            status: HashMap::new(),
            library: Library::default(),
            library_rev: 0,
            collections,
            playlists: HashMap::new(),
            connecting: false,
            connect_error: None,
            cache_used: None,
            synced: HashMap::new(),
            read: HashSet::new(),
            read_at: HashMap::new(),
            libraries: HashMap::new(),
            chosen: HashSet::new(),
            aside: HashMap::new(),
            artist_pictures: HashMap::new(),
            abouts: abouts::Abouts::default(),
            downloading: HashSet::new(),
            fetching: HashSet::new(),
            cover_epoch: 0,
            history: config::load_history(),
            history_rev: 0,
            queue: Vec::new(),
            queue_rev: 0,
            at: 0,
            asked: 0,
            heard: Heard::default(),
            leaves: Vec::new(),
            song_no: 0,
            playing: false,
            loading: false,
            shuffle: false,
            deck,
            elapsed: 0.,
            next_up: None,
            next_failed: false,
            in_order: false,
            next_in_order: false,
            wind: None,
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
            fades_until: None,
            sounds_at: None,
            closed: false,
            interrupted: false,
            hearing: Default::default(),
            sleep: Sleep::Never,
            nightfall: Default::default(),
            metered: false,
            held: false,
            on_its_own: false,
            failed: 0,
            dice: Dice::new(),
            company: Default::default(),
            saved: (0, None),
            lyrics: Lyrics::Unloaded,
            readings: Vec::new(),
            ruby: Vec::new(),
            english: Vec::new(),
            translation: Translation::None,
            show_english: true,
            lyric_timing: LyricsTiming::default(),
            lyrics_online: None,
            lyrics_own: false,
            asking: Default::default(),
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
        this.restore_queue(cx);
        // All that is read at the start was read by now.
        wrong.extend(own_unread.iter().map(not_read).chain(done_without(&this.settings)));
        if !wrong.is_empty() {
            this.say(wrong.join(" "), cx);
        }
        this.recall_library(cx);
        for source in this.sources_on().cloned().collect::<Vec<_>>() {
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
        self.notice = Some(Notice { text, since: Instant::now(), undo: None });
        cx.notify();
    }

    /// The same for what came about by itself. A line with Undo stays: with it
    /// would go what it can bring back.
    fn say_after(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        if self.notice.as_ref().is_some_and(|notice| notice.undo.is_some()) {
            self.news = Some(text.into());
        } else {
            self.say(text, cx);
        }
    }

    pub fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        if let Some(text) = self.news.take() {
            self.say(text, cx);
        }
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
        cx.notify();
    }

    pub fn try_own(&mut self, change: impl FnOnce(&mut own::Own), cx: &mut Context<Self>) {
        let before = (self.own.manners(), self.own.cuts());
        change(&mut self.own);
        if self.own.manners() != before.0 {
            phone::set_manners(self.own.manners());
        }
        if self.own.cuts() != before.1 {
            self.deck.set_cuts(self.own.cuts());
        }
        parts::set_rows(self.own.compact, self.own.row_covers);
        // Its buttons and its picture are among them.
        self.publish();
        cx.notify();
    }

    /// The big player shows this page now.
    pub fn note_side(&mut self, side: own::OpensOn, cx: &mut Context<Self>) {
        self.own.last_side = side;
        if self.own.keeps_side {
            self.write_settings(cx);
        }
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
                self.interrupted |= self.is_going() || self.company.goes_along();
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
            .sources_on()
            .filter(|source| {
                matches!(source.kind, SourceKind::Local { .. }) || matches!(self.status.get(&source.id), Some(Status::Failed(_)))
            })
            .cloned()
            .collect();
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

    pub fn repeat(&self) -> Repeat {
        self.settings.playback.repeat
    }
}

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

/// What to tell of a file that the engine could not load. One that is damaged
/// is moved out of the way, or nothing could be saved any more. One that could
/// not be read may well be whole: it stays, and nothing is saved over it.
fn not_loaded(what: &str, err: &anyhow::Error) -> String {
    let aside = err.downcast_ref::<config::Broken>().and_then(|broken| keep::set_aside(&broken.path));
    unreadable(&format!("Your {what}"), aside.as_deref().ok_or(&format!("{err:#}")))
}

/// What to tell of the files that the engine gives no error for, each once.
fn done_without(settings: &Settings) -> Vec<String> {
    let files = config::unread_files();
    // Settings that were read in part are still in their place, and would be
    // told of with every start. As they were they are kept beside it.
    if files.iter().any(|file| file.partly && file.kept.is_ok())
        && let Err(err) = config::save_settings(settings)
    {
        log::warn!("the settings that could be read were not saved: {err:#}");
    }
    files.iter().map(not_read).collect()
}

/// The same for one that is done without, or with what could be read of it.
fn not_read(file: &Unread) -> String {
    let what = match file.path.file_name().and_then(|name| name.to_str()) {
        Some("session.json") => "queue",
        Some("history.json") => "record of what was played",
        _ => "settings",
    };
    let what = if file.partly { format!("Some of your {what}") } else { format!("Your {what}") };
    unreadable(&what, file.kept.as_deref())
}

/// `kept`: where the file is now, or why nothing is saved over it.
fn unreadable(what: &str, kept: Result<&Path, &String>) -> String {
    match kept {
        Ok(path) => {
            let name = path.file_name().unwrap_or(path.as_os_str());
            format!("{what} could not be read. The file is kept as {}.", name.to_string_lossy())
        }
        Err(why) => format!("{what} could not be read, and changes are not saved: {why}"),
    }
}

/// The settings kept, or a phone's own to begin with: songs from servers are
/// kept on it after playing, since the network comes and goes.
fn first_settings(place: &Place) -> Settings {
    // Asked in any case: one it cannot read, the engine saves nothing over.
    let kept = config::load_settings();
    // And one it can make nothing of, it has moved out of the way.
    if std::fs::read(place.config.join("settings.json")).is_ok() {
        return kept;
    }
    Settings { song_cache: true, song_cache_mb: 2048, ..Settings::default() }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Mutex, MutexGuard};

    use gpui_kit::{AppContext as _, AsyncApp, Context, Entity};
    use symphh_engine::config::{self, ThemeChoice};

    use super::keep::tests::place;
    pub use super::shelf::tests::track;
    use super::{Session, done_without, first_settings, not_loaded, plainly};
    use crate::place::Place;

    /// Give the engine the folders of this test. It has one set of them for
    /// the whole program, so they are this test's for as long as it holds on.
    fn folders(place: &Place) -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        let held = ONE.lock().unwrap_or_else(|broken| broken.into_inner());
        config::set_dirs(config::Dirs { config: place.config.clone(), data: place.data.clone(), cache: place.cache.clone() });
        held
    }

    /// Do something with a session that has nothing in it yet, with no window
    /// and in folders of its own. Time stands still for it: it has no ticks.
    pub fn with_session(name: &str, does: impl FnOnce(&mut Session, &mut Context<Session>) + 'static) {
        let place = place(name);
        let _held = folders(&place);
        let home = place.home.clone();
        gpui_platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            let session = cx.new(|cx| Session::start(place, cx));
            session.update(cx, does);
            // Not before it runs, or it would not stop.
            cx.spawn(async |cx| cx.update(|cx| cx.quit())).detach();
        });
        let _ = std::fs::remove_dir_all(home);
    }

    /// The same with the whole app, for what needs a window and time.
    pub fn with_app(name: &str, does: impl AsyncFnOnce(Entity<Session>, &mut AsyncApp) + 'static) {
        let place = place(name);
        let _held = folders(&place);
        let home = place.home.clone();
        gpui_platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            let session = cx.new(|cx| Session::start(place, cx));
            cx.spawn(async move |cx| {
                does(session, cx).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn no_file_is_lost_for_being_odd() {
        let place = place("odd-files");
        let _held = folders(&place);
        let file = |name: &str| place.config.join(name);

        let first = first_settings(&place);
        assert_eq!((first.song_cache, first.song_cache_mb), (true, 2048), "a phone's own, with no file yet");

        // One value that only a later version knows costs itself alone.
        let odd = r#"{"theme": "dark", "visualizer": "hologram", "song_cache": false, "song_cache_mb": 700}"#;
        std::fs::write(file("settings.json"), odd).unwrap();
        let kept = first_settings(&place);
        assert_eq!((kept.theme, kept.song_cache, kept.song_cache_mb), (ThemeChoice::Dark, false, 700));
        assert_eq!(std::fs::read_to_string(file("settings.json.broken")).unwrap(), odd);

        // Half a file holds no settings. It goes beside the one from before.
        std::fs::write(file("settings.json"), r#"{"theme": "da"#).unwrap();
        assert_eq!(first_settings(&place).song_cache_mb, 2048);
        assert!(!file("settings.json").exists());
        assert_eq!(std::fs::read_to_string(file("settings.json.broken")).unwrap(), odd);
        assert_eq!(std::fs::read_to_string(file("settings.json.broken-2")).unwrap(), r#"{"theme": "da"#);

        std::fs::write(file("sources.json"), "[{").unwrap();
        let told = not_loaded("sources", &config::load_sources().unwrap_err());
        assert_eq!(told, "Your sources could not be read. The file is kept as sources.json.broken.");
        config::save_sources(&[]).expect("the damaged one is out of the way");

        // One that is there and cannot be read is left alone.
        std::fs::create_dir(file("collections.json")).unwrap();
        let told = not_loaded("likes and playlists", &config::load_collections().unwrap_err());
        assert!(told.starts_with("Your likes and playlists could not be read, and changes are not saved: "), "{told}");
        assert!(file("collections.json").exists() && !file("collections.json.broken").exists());

        // What the engine does without is told too, once.
        assert!(!config::unread_files().is_empty(), "the settings above");
        std::fs::write(file("settings.json"), odd).unwrap();
        std::fs::write(file("session.json"), "{").unwrap();
        std::fs::create_dir(file("history.json")).unwrap();
        let kept = first_settings(&place);
        let _ = (config::load_session(), config::load_history());
        let told = done_without(&kept);
        assert_eq!(told.len(), 3, "{told:?}");
        assert_eq!(told[0], "Some of your settings could not be read. The file is kept as settings.json.broken.");
        assert_eq!(told[1], "Your queue could not be read. The file is kept as session.json.broken.");
        let record = "Your record of what was played could not be read, and changes are not saved: ";
        assert!(told[2].starts_with(record) && told[2].len() > record.len(), "{}", told[2]);
        assert_eq!(first_settings(&place), kept, "what could be read of them is there again");
        assert!(done_without(&kept).is_empty(), "and nothing is said of them with the next start");
        let _ = std::fs::remove_dir_all(place.home);
    }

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

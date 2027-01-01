//! The playing song's lyrics, and the dictionary Japanese is read with.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::Context;
use symphh_engine::config::{Collections, LyricsChoice, LyricsPick};
use symphh_engine::dictionary::{self, Dictionary};
use symphh_engine::library::{LyricLine, LyricsTiming, Track, TrackKey, parse_lyrics};
use symphh_engine::romanize::{self, Ruby};
use symphh_engine::sources;

use super::{Download, Lyrics, Session, Translation};

/// The reading of each line in Latin letters and, for Japanese, its furigana,
/// with the dictionary in use now.
fn readings_of(lines: &[LyricLine]) -> (Vec<Option<String>>, Vec<Option<Vec<Ruby>>>) {
    let japanese = romanize::looks_japanese(lines.iter().map(|line| line.text.as_str()));
    let readings = lines.iter().map(|line| romanize::romanize(&line.text, japanese)).collect();
    let ruby = lines.iter().map(|line| if japanese { romanize::furigana(&line.text) } else { None }).collect();
    (readings, ruby)
}

/// The timing at which a line stamped `at` is sung at `song` seconds.
fn delay_for(at: f32, speed: f32, song: f32) -> LyricsTiming {
    LyricsTiming { delay: song - at / speed, speed }.tidied()
}

/// Where the person wants a song's lyrics from.
fn picked(picks: &[LyricsPick], track: &TrackKey) -> LyricsChoice {
    picks.iter().find(|pick| pick.track == *track).map(|pick| pick.choice).unwrap_or_default()
}

/// Keep that for the song. Automatic is how it is with any, and not kept.
fn pick(picks: &mut Vec<LyricsPick>, track: TrackKey, choice: LyricsChoice) {
    picks.retain(|pick| pick.track != track);
    if choice != LyricsChoice::Auto {
        picks.push(LyricsPick { track, choice });
    }
}

/// Keep nothing for the song, neither for its own lyrics nor for the online ones.
fn reset(collections: &mut Collections, track: &TrackKey) {
    pick(&mut collections.lyrics, track.clone(), LyricsChoice::Auto);
    for online in [false, true] {
        collections.set_lyric_timing(track.clone(), online, LyricsTiming::default());
    }
}

/// Whether the English there is stays: lyrics, and a machine that was asked for
/// other English had not a line of it.
fn stays(before: Translation, found: Option<&sources::translate::Translation>) -> bool {
    before == Translation::FromLyrics && !found.is_some_and(|found| found.lines.iter().any(Option::is_some))
}

/// Whether these can go by with a song of this length: none has a time. Where
/// nobody knows the length, they stay where they are put.
fn rolls(lines: &[LyricLine], length: f32) -> bool {
    length > 0. && lines.iter().all(|line| line.at.is_none())
}

/// Which text an answer about lyrics is for. By the time it comes another song
/// may be on, or the song's lyrics may be wanted from elsewhere: only what was
/// asked for last counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Asking(u64);

impl Asking {
    /// Ask for another text. No answer from before is taken any more.
    pub(super) fn anew(&mut self) -> Self {
        self.0 += 1;
        *self
    }
}

impl Session {
    /// The Lyrics screen shows: have the playing song's lyrics fetched, if
    /// they were not yet. Costs nothing when called again.
    pub fn want_lyrics(&mut self, cx: &mut Context<Self>) {
        if matches!(self.lyrics, Lyrics::Unloaded) && self.current().is_some() {
            self.load_lyrics(cx);
        }
    }

    /// Look again, though none were found lately.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.current() {
            sources::forget_missing_lyrics(track);
        }
        self.load_lyrics(cx);
    }

    /// Where the song is on the lyrics' own clock, which the person can have
    /// moved for these lyrics, for all, and for Bluetooth.
    pub fn lyric_position(&self) -> f32 {
        self.lyric_timing.in_lyrics(self.position() - self.lyric_lag())
    }

    /// When in the song a line stamped `at` is sung.
    pub fn sung_at(&self, at: f32) -> f32 {
        (self.lyric_timing.in_song(at) + self.lyric_lag()).max(0.)
    }

    /// Seconds by which all lyrics come later.
    fn lyric_lag(&self) -> f32 {
        self.own.lyrics_delay + if self.by_bluetooth() { self.own.lyrics_delay_bluetooth } else { 0. }
    }

    /// Whether the lyrics on the screen have times, and so can be moved.
    pub fn lyrics_timed(&self) -> bool {
        matches!(&self.lyrics, Lyrics::Ready(lines) if lines.iter().any(|line| line.at.is_some()))
    }

    /// Whether they have none, and move through the page all the same.
    pub fn lyrics_roll(&self) -> bool {
        self.own.lyrics_roll && matches!(&self.lyrics, Lyrics::Ready(lines) if rolls(lines, self.length()))
    }

    /// Move the lyrics on the screen to `timing`, and keep it for them: for
    /// this song, and for its own lyrics or the online ones, whichever these
    /// are. The desktop app keeps it the same way. `save`: write it down too,
    /// which a finger that still moves does not.
    pub fn time_lyrics(&mut self, timing: LyricsTiming, save: bool, cx: &mut Context<Self>) {
        let (Some(key), Some(online)) = (self.current().map(Track::key), self.lyrics_online) else { return };
        self.lyric_timing = timing.tidied();
        self.collections.set_lyric_timing(key, online, self.lyric_timing);
        if save {
            self.save_collections(cx);
        }
        cx.notify();
    }

    /// The line stamped `at` is sung just now: move the lyrics so that it is.
    pub fn sung_now(&mut self, at: f32, cx: &mut Context<Self>) {
        let speed = self.lyric_timing.speed;
        self.time_lyrics(delay_for(at, speed, self.position() - self.lyric_lag()), true, cx);
    }

    /// Where the playing song's lyrics are to come from.
    pub fn lyrics_choice(&self) -> LyricsChoice {
        self.current().map_or(LyricsChoice::Auto, |track| picked(&self.collections.lyrics, &track.key()))
    }

    /// Take the playing song's lyrics from there, now and whenever it plays.
    /// The online ones are then asked for though nothing else is looked up
    /// online. The desktop app keeps the choice the same way.
    pub fn choose_lyrics(&mut self, choice: LyricsChoice, cx: &mut Context<Self>) {
        let Some(key) = self.current().map(Track::key).filter(|_| choice != self.lyrics_choice()) else { return };
        pick(&mut self.collections.lyrics, key, choice);
        self.save_collections(cx);
        self.change_lyrics(cx);
    }

    /// The playing song's lyrics are again as they come: not moved, and from
    /// where they are found.
    pub fn reset_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.current().map(Track::key) else { return };
        let chosen = self.lyrics_choice();
        reset(&mut self.collections, &key);
        self.save_collections(cx);
        self.lyric_timing = Default::default();
        if chosen != LyricsChoice::Auto {
            self.change_lyrics(cx);
        }
    }

    /// Have the lyrics from where they are wanted now.
    fn change_lyrics(&mut self, cx: &mut Context<Self>) {
        // A translation and a timing belong to the text they were made for.
        self.english.clear();
        self.translation = Translation::None;
        self.lyric_timing = Default::default();
        self.lyrics_online = None;
        self.load_lyrics(cx);
    }

    fn load_lyrics(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(track) = self.current().cloned() else { return };
        let asking = self.asking.anew();
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.lyrics = Lyrics::Missing;
            return;
        };
        self.lyrics = Lyrics::Loading;
        let (online, choice) = (self.settings.auto_fetch, self.lyrics_choice());
        // The same as for the song itself: none are looked for in passing.
        let settles = self.settles();
        let executor = cx.background_executor().clone();
        let find = async move {
            let found = sources::lyrics(&source, &track, online, choice)?;
            let from = found.as_ref().map(|found| (found.origin, found.other));
            let lines = found.map(|found| parse_lyrics(&found.text)).unwrap_or_default();
            let japanese = romanize::looks_japanese(lines.iter().map(|line| line.text.as_str()));
            // Which dictionary these are read with, to notice a change meanwhile.
            let read_with = romanize::generation();
            let read = readings_of(&lines);
            let texts: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
            anyhow::Ok((lines, read, sources::translate::source_language(&texts, japanese), from, read_with))
        };
        cx.spawn(async move |this, cx| {
            if !settles.is_zero() {
                executor.timer(settles).await;
                if !this.update(cx, |this, _| this.asking == asking).unwrap_or(false) {
                    return;
                }
            }
            let result = executor.spawn(find).await;
            this.update(cx, |this, cx| {
                if this.asking != asking {
                    return;
                }
                cx.notify();
                this.lyrics_rev += 1;
                let (lines, (readings, ruby), language, from, read_with) = match result {
                    Ok(read) => read,
                    Err(err) => {
                        log::warn!("lyrics: {err:#}");
                        this.lyrics = Lyrics::Failed;
                        return;
                    }
                };
                this.lyrics_online = from.map(|(origin, _)| origin == sources::LyricsOrigin::Online);
                // Beside online ones the only others there can be are its own.
                this.lyrics_own = from.is_some_and(|(origin, other)| origin == sources::LyricsOrigin::Provided || other);
                this.lyric_timing = match (this.lyrics_online, this.current().map(Track::key)) {
                    (Some(online), Some(key)) => this.collections.lyric_timing(&key, online),
                    _ => Default::default(),
                };
                (this.readings, this.ruby, this.language) = (readings, ruby, language);
                this.lyrics = if lines.is_empty() { Lyrics::Missing } else { Lyrics::Ready(lines) };
                if romanize::generation() != read_with {
                    this.reread_lyrics(cx);
                }
                this.translate_by_itself(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Read the lyrics on the screen again, with the dictionary in use now.
    fn reread_lyrics(&mut self, cx: &mut Context<Self>) {
        let Lyrics::Ready(lines) = &self.lyrics else { return };
        let (lines, asking) = (lines.clone(), self.asking);
        let task = cx.background_executor().spawn(async move { (romanize::generation(), readings_of(&lines)) });
        cx.spawn(async move |this, cx| {
            let (read_with, (readings, ruby)) = task.await;
            this.update(cx, |this, cx| {
                if this.asking != asking {
                    return;
                }
                if romanize::generation() != read_with {
                    this.reread_lyrics(cx);
                    return;
                }
                (this.readings, this.ruby) = (readings, ruby);
                this.lyrics_rev += 1;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Fetch English without being asked for it, if that is what the settings
    /// say.
    pub fn translate_by_itself(&mut self, cx: &mut Context<Self>) {
        if self.own.lyrics_translate && self.can_translate() && self.english.is_empty() {
            self.toggle_translation(false, cx);
        }
    }

    /// Whether there is anything to translate: lyrics in another language
    /// than English.
    pub fn can_translate(&self) -> bool {
        matches!(self.lyrics, Lyrics::Ready(_)) && self.language.is_some()
    }

    /// Whether a machine can be asked for English that is not a machine's yet.
    pub fn can_translate_by_machine(&self) -> bool {
        self.can_translate() && !matches!(self.translation, Translation::Done | Translation::CutShort)
    }

    /// The Translate button: fetch English for the lyrics, or hide it and
    /// show it again once it is here. `machine`: have it translated, even
    /// where there are English lyrics. Those can be of another version.
    pub fn toggle_translation(&mut self, machine: bool, cx: &mut Context<Self>) {
        if self.translation == Translation::Working {
            return;
        }
        cx.notify();
        if !self.english.is_empty() && !machine {
            self.show_english = !self.show_english;
            self.lyrics_rev += 1;
            return;
        }
        let (Lyrics::Ready(lines), Some(language), Some(track)) = (&self.lyrics, self.language, self.current().cloned())
        else {
            return;
        };
        let before = std::mem::replace(&mut self.translation, Translation::Working);
        self.show_english = true;
        let (lines, asking) = (lines.clone(), self.asking);
        let task = cx.background_executor().spawn(async move { sources::english(&track, &lines, language, machine) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.asking != asking {
                    return;
                }
                this.translation = match result {
                    _ if stays(before, result.as_ref().ok()) => {
                        let why = match &result {
                            Ok(found) if found.cut_short => "MyMemory translates no more today.",
                            _ => "MyMemory had no translation.",
                        };
                        this.say(format!("{why} The lyrics from LRCLIB stay."), cx);
                        before
                    }
                    Ok(found) if found.lines.iter().any(Option::is_some) || found.cut_short => {
                        this.english = found.lines;
                        match (found.cut_short, found.from_lyrics) {
                            (true, _) => Translation::CutShort,
                            (false, true) => Translation::FromLyrics,
                            (false, false) => Translation::Done,
                        }
                    }
                    Ok(_) => Translation::Failed,
                    Err(err) => {
                        log::warn!("translation: {err:#}");
                        Translation::Failed
                    }
                };
                this.lyrics_rev += 1;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- Dictionaries --------------------------------------------------

    /// Read with the one in use, and fetch what is wanted and not here: a
    /// download that was cut off, or other files than the last version read.
    pub(super) fn start_dictionaries(&mut self, cx: &mut Context<Self>) {
        self.read_with_dictionary(cx);
        let Ok(root) = dictionary::root() else { return };
        dictionary::clear_leftovers(&root);
        for wanted in dictionary::missing(&root, &self.settings.dictionaries_wanted) {
            self.fetch_dictionary(wanted, cx);
        }
    }

    /// Whether kanji in the lyrics go unread because there is no dictionary.
    pub fn lacks_dictionary(&self) -> bool {
        let wanted = self.settings.furigana || self.settings.romanize_lyrics;
        let Lyrics::Ready(lines) = &self.lyrics else { return false };
        let texts = || lines.iter().map(|line| line.text.as_str());
        wanted
            && self.settings.japanese_dictionary.is_none()
            && texts().any(|text| text.contains(|c| matches!(c, '\u{4e00}'..='\u{9fff}')))
            && romanize::looks_japanese(texts())
    }

    pub fn has_dictionary(&self, dictionary: Dictionary) -> bool {
        dictionary::root().is_ok_and(|root| dictionary::is_installed(&root, dictionary))
    }

    /// The question on first start was answered with no.
    pub fn decline_dictionary(&mut self, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.dictionary_asked = true, cx);
    }

    /// Get a dictionary and read with it.
    pub fn get_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        self.change_settings(
            |settings| {
                settings.dictionary_asked = true;
                dictionary::use_one(&mut settings.japanese_dictionary, &mut settings.dictionaries_wanted, Some(dictionary));
            },
            cx,
        );
        // Here already, perhaps.
        self.read_with_dictionary(cx);
        self.fetch_dictionary(dictionary, cx);
    }

    /// Stop a dictionary's download, or delete it from the phone.
    pub fn remove_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        if let Some(download) = self.dictionaries.remove(&dictionary) {
            download.cancel.store(true, Ordering::Relaxed);
        }
        self.change_settings(
            |settings| {
                dictionary::forget(&mut settings.japanese_dictionary, &mut settings.dictionaries_wanted, dictionary);
            },
            cx,
        );
        // Its files go once reading has moved on from them.
        self.removals.push(dictionary);
        self.read_with_dictionary(cx);
        cx.notify();
    }

    fn fetch_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        cx.notify();
        if self.has_dictionary(dictionary) || self.dictionaries.get(&dictionary).is_some_and(|download| download.running) {
            return;
        }
        let (got, cancel) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let download = Download { running: true, failed: None, got: got.clone(), cancel: cancel.clone() };
        self.dictionaries.insert(dictionary, download);
        // Show how far it has got while it is on its way.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                let running = this.update(cx, |this, cx| {
                    cx.notify();
                    this.dictionaries.values().any(|download| download.running)
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        let task = cx.background_executor().spawn({
            let cancel = cancel.clone();
            async move { dictionary::fetch(dictionary, &got, &cancel) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // One stopped and asked for again is another one's business.
                let ours = this.dictionaries.get(&dictionary).is_some_and(|download| Arc::ptr_eq(&download.cancel, &cancel));
                match result {
                    Ok(()) => {
                        if ours {
                            this.dictionaries.remove(&dictionary);
                        }
                        if this.settings.japanese_dictionary == Some(dictionary) {
                            this.read_with_dictionary(cx);
                        }
                    }
                    Err(err) if err.is::<dictionary::Cancelled>() => {}
                    Err(err) => {
                        let reason = format!("{err:#}");
                        if let Some(download) = this.dictionaries.get_mut(&dictionary).filter(|_| ours) {
                            download.running = false;
                            download.failed = Some(reason.clone());
                        }
                        this.say(format!("{} could not be fetched: {reason}", dictionary.name()), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open the dictionary in use, if it is here, and read Japanese with it
    /// from now on; with none otherwise. Of several changes close together
    /// only the last takes effect.
    fn read_with_dictionary(&mut self, cx: &mut Context<Self>) {
        self.reader_asked += 1;
        let (asked, in_use) = (self.reader_asked, self.settings.japanese_dictionary);
        let task = cx.background_executor().spawn(async move {
            let root = dictionary::root()?;
            let kind = dictionary::readable(&root, in_use);
            kind.map(|kind| romanize::open(kind, &dictionary::folder(&root, kind))).transpose()
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.reader_asked != asked {
                    return;
                }
                let reader = result.unwrap_or_else(|err| {
                    this.say(format!("The dictionary could not be opened: {err:#}"), cx);
                    None
                });
                romanize::set_reader(reader);
                // Search reads names with it too, and keeps what it read.
                this.library.forget_readings();
                this.library_rev += 1;
                this.reread_lyrics(cx);
                this.delete_removed(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn delete_removed(&mut self, cx: &mut Context<Self>) {
        let mut removed = std::mem::take(&mut self.removals);
        // One asked for again meanwhile stays.
        removed.retain(|dictionary| !self.settings.dictionaries_wanted.contains(dictionary));
        if removed.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let root = dictionary::root()?;
            removed.into_iter().try_for_each(|dictionary| dictionary::remove(&root, dictionary))
        });
        cx.spawn(async move |this, cx| {
            if let Err(err) = task.await {
                this.update(cx, |this, cx| this.say(format!("The dictionary could not be removed: {err:#}"), cx)).ok();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(song: &str) -> TrackKey {
        serde_json::from_value(serde_json::json!({ "source_id": "s", "locator": { "File": song } })).unwrap()
    }

    #[test]
    fn where_lyrics_come_from_is_kept_for_each_song() {
        let mut collections = Collections::default();
        assert_eq!(picked(&collections.lyrics, &key("a")), LyricsChoice::Auto);
        pick(&mut collections.lyrics, key("a"), LyricsChoice::Online);
        pick(&mut collections.lyrics, key("b"), LyricsChoice::Online);
        pick(&mut collections.lyrics, key("b"), LyricsChoice::Provided);

        let kept = serde_json::to_string(&collections).unwrap();
        let mut again: Collections = serde_json::from_str(&kept).unwrap();
        let choices = ["a", "b", "c"].map(|song| picked(&again.lyrics, &key(song)));
        assert_eq!(choices, [LyricsChoice::Online, LyricsChoice::Provided, LyricsChoice::Auto]);

        pick(&mut again.lyrics, key("a"), LyricsChoice::Auto);
        assert_eq!(again.lyrics, [LyricsPick { track: key("b"), choice: LyricsChoice::Provided }], "automatic is not kept");
    }

    #[test]
    fn a_reset_takes_all_that_was_set_for_one_song() {
        let mut collections = Collections::default();
        let moved = LyricsTiming { delay: 1.5, speed: 1. };
        for song in ["a", "b"] {
            pick(&mut collections.lyrics, key(song), LyricsChoice::Online);
            collections.set_lyric_timing(key(song), false, moved);
            collections.set_lyric_timing(key(song), true, moved);
        }
        reset(&mut collections, &key("a"));
        assert_eq!(picked(&collections.lyrics, &key("a")), LyricsChoice::Auto);
        assert!([false, true].into_iter().all(|online| !collections.lyric_timing(&key("a"), online).is_set()));
        assert_eq!(picked(&collections.lyrics, &key("b")), LyricsChoice::Online, "the other song keeps its own");
        assert!([false, true].into_iter().all(|online| collections.lyric_timing(&key("b"), online) == moved));
    }

    #[test]
    fn lyrics_roll_only_without_times_and_in_a_song_of_known_length() {
        let lines = |times: [Option<f32>; 2]| times.map(|at| LyricLine { at, text: "la".into() });
        assert!(rolls(&lines([None, None]), 200.));
        assert!(!rolls(&lines([None, Some(3.)]), 200.));
        assert!(!rolls(&lines([None, None]), 0.), "or whoever scrolls would be taken back to the top");
    }

    #[test]
    fn an_answer_for_another_song_is_not_taken() {
        let mut now = Asking::default();
        let first = now.anew();
        assert_eq!(now, first, "nothing else was asked for");
        // Another song is put on, or this one's lyrics are wanted from elsewhere.
        let second = now.anew();
        assert_ne!(now, first);
        assert_eq!(now, second);
    }

    #[test]
    fn english_lyrics_only_give_way_to_a_translation() {
        let found = |lines: &[Option<&str>], cut_short| sources::translate::Translation {
            lines: lines.iter().map(|line| line.map(Into::into)).collect(),
            from_lyrics: false,
            cut_short,
        };
        let lyrics = Translation::FromLyrics;
        assert!(stays(lyrics, None), "it could not be asked");
        assert!(stays(lyrics, Some(&found(&[None, None], false))));
        assert!(stays(lyrics, Some(&found(&[None, None], true))), "its allowance for the day was used up before");
        assert!(!stays(lyrics, Some(&found(&[None, Some("Rain")], false))));
        assert!(!stays(lyrics, Some(&found(&[Some("Rain"), None], true))));
        assert!(!stays(Translation::None, None), "there was no English to keep");
        assert!(!stays(Translation::Failed, Some(&found(&[None], true))));
    }

    #[test]
    fn a_line_that_is_heard_is_sung_just_then() {
        for (at, speed, song) in [(30., 1., 32.4), (30., 1.1, 26.), (12.5, 0.9, 14.)] {
            let timing = delay_for(at, speed, song);
            assert_eq!(timing.speed, speed);
            assert!((timing.in_song(at) - song).abs() < 0.051, "{timing:?} puts {at} at {}", timing.in_song(at));
        }
        assert_eq!(delay_for(100., 1., 20.).delay, -10., "never further than it can be set by hand");
    }
}

//! The playing song's lyrics, and the dictionary Japanese is read with.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::Context;
use symphh_engine::config::LyricsChoice;
use symphh_engine::dictionary::{self, Dictionary};
use symphh_engine::library::{LyricLine, LyricsTiming, Track, parse_lyrics};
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

    fn load_lyrics(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(track) = self.current().cloned() else { return };
        if self.watches() {
            self.lyrics = Lyrics::Missing;
            return;
        }
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.lyrics = Lyrics::Missing;
            return;
        };
        self.lyrics = Lyrics::Loading;
        let (song_no, online) = (self.song_no, self.settings.auto_fetch);
        let key = track.key();
        let choice = self.collections.lyrics.iter().find(|pick| pick.track == key).map_or(LyricsChoice::Auto, |pick| pick.choice);
        // The same as for the song itself: none are looked for in passing.
        let settles = self.settles();
        let executor = cx.background_executor().clone();
        let find = async move {
            let found = sources::lyrics(&source, &track, online, choice)?;
            let origin = found.as_ref().map(|found| found.origin);
            let lines = found.map(|found| parse_lyrics(&found.text)).unwrap_or_default();
            let japanese = romanize::looks_japanese(lines.iter().map(|line| line.text.as_str()));
            // Which dictionary these are read with, to notice a change meanwhile.
            let read_with = romanize::generation();
            let read = readings_of(&lines);
            let texts: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
            anyhow::Ok((lines, read, sources::translate::source_language(&texts, japanese), origin, read_with))
        };
        cx.spawn(async move |this, cx| {
            if !settles.is_zero() {
                executor.timer(settles).await;
                if !this.update(cx, |this, _| this.song_no == song_no).unwrap_or(false) {
                    return;
                }
            }
            let result = executor.spawn(find).await;
            this.update(cx, |this, cx| {
                // Another song started meanwhile.
                if this.song_no != song_no {
                    return;
                }
                cx.notify();
                this.lyrics_rev += 1;
                let (lines, (readings, ruby), language, origin, read_with) = match result {
                    Ok(read) => read,
                    Err(err) => {
                        log::warn!("lyrics: {err:#}");
                        this.lyrics = Lyrics::Failed;
                        return;
                    }
                };
                this.lyrics_online = origin.map(|origin| origin == sources::LyricsOrigin::Online);
                this.lyric_timing = match (origin, this.current().map(Track::key)) {
                    (Some(origin), Some(key)) => {
                        this.collections.lyric_timing(&key, origin == sources::LyricsOrigin::Online)
                    }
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
        let (lines, song_no) = (lines.clone(), self.song_no);
        let task = cx.background_executor().spawn(async move { (romanize::generation(), readings_of(&lines)) });
        cx.spawn(async move |this, cx| {
            let (read_with, (readings, ruby)) = task.await;
            this.update(cx, |this, cx| {
                if this.song_no != song_no {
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
            self.toggle_translation(cx);
        }
    }

    /// Whether there is anything to translate: lyrics in another language
    /// than English.
    pub fn can_translate(&self) -> bool {
        matches!(self.lyrics, Lyrics::Ready(_)) && self.language.is_some()
    }

    /// The Translate button: fetch English for the lyrics, or hide it and
    /// show it again once it is here.
    pub fn toggle_translation(&mut self, cx: &mut Context<Self>) {
        if self.translation == Translation::Working {
            return;
        }
        cx.notify();
        if !self.english.is_empty() {
            self.show_english = !self.show_english;
            self.lyrics_rev += 1;
            return;
        }
        let (Lyrics::Ready(lines), Some(language), Some(track)) = (&self.lyrics, self.language, self.current().cloned())
        else {
            return;
        };
        self.translation = Translation::Working;
        self.show_english = true;
        let (lines, song_no) = (lines.clone(), self.song_no);
        let task = cx.background_executor().spawn(async move { sources::english(&track, &lines, language, false) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.song_no != song_no {
                    return;
                }
                this.translation = match result {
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
    use super::delay_for;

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

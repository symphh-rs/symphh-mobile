//! The sources, and the library, likes and playlists made of them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::Context;
use symphh_engine::config::{self, Playlist, Settings, SourceConfig, SourceKind};
use symphh_engine::library::{Library, SourceArtist, Track, TrackKey};
use symphh_engine::secrets;
use symphh_engine::sources::{self, ServerKind};

use super::keep::{self, Remembered};
use super::{AlbumSort, Found, PHONE_MUSIC, ServerPlaylists, Session, Status, TrackSort};
use crate::phone;

/// Whether these are the same songs, with the same in them.
fn same(before: &[Track], now: &[Track]) -> bool {
    let told = |track: &Track| serde_json::to_string(track).ok();
    before.len() == now.len() && before.iter().zip(now).all(|(before, now)| told(before) == told(now))
}

/// Switch on the sources that were shown until now, for when the others join
/// them. Whether any was off.
fn keep_on(sources: &mut [SourceConfig], shown: &[String]) -> bool {
    let mut switched = false;
    for source in sources.iter_mut().filter(|source| !source.enabled && shown.contains(&source.id)) {
        source.enabled = true;
        switched = true;
    }
    switched
}

/// The sources that are asked who listens and which groups there are: those
/// that are shown, and the ones that the song that is on and the group are of.
fn asked<'a>(
    settings: &Settings,
    sources: &'a [SourceConfig],
    song: Option<&str>,
    group: Option<&str>,
) -> impl Iterator<Item = &'a SourceConfig> {
    let of = move |id: &str| song == Some(id) || group == Some(id);
    sources.iter().filter(move |source| settings.shows(sources, &source.id) || of(&source.id))
}

/// The songs that the queue goes on with when it ends: what is shown, or while
/// that is one source, all of the source that the song is of. Which one is
/// looked at makes no difference to the music.
pub(super) fn goes_on_with<'a>(
    settings: &Settings,
    library: &'a Library,
    synced: &'a HashMap<String, Vec<Track>>,
    song: Option<&Track>,
) -> &'a [Track] {
    match song {
        Some(song) if !settings.several_sources => synced.get(&song.source_id).map_or(&[], Vec::as_slice),
        _ => &library.tracks[..library.shown_tracks],
    }
}

/// Whether to offer one of the user's own playlists for a song of this source.
/// It need not be the one that is shown: then it is as if it were.
fn offers(settings: &Settings, sources: &[SourceConfig], playlist: &[TrackKey], source: &str) -> bool {
    Settings { shown_source: Some(source.into()), ..settings.clone() }.shows_list(sources, playlist)
}

/// Whether any of these songs is of this source and its cover is not here yet.
fn waits_for_cover<'a>(songs: impl IntoIterator<Item = &'a Track>, source: &str) -> bool {
    let here = |track: &Track| track.cover.as_ref().is_some_and(|cover| cover.exists());
    songs.into_iter().any(|track| track.source_id == source && track.cover_id.is_some() && !here(track))
}

/// The cover of a song among these, which have just come from this source.
fn cover_among(covers: &[(String, PathBuf)], source: &str, track: &Track) -> Option<PathBuf> {
    let (_, path) = covers.iter().find(|(id, _)| track.source_id == source && track.cover_id.as_ref() == Some(id))?;
    path.exists().then(|| path.clone())
}

/// Whether every source is shown and was read. Otherwise what one of them
/// needs looks left over.
fn all_read(
    settings: &Settings,
    sources: &[SourceConfig],
    status: &HashMap<String, Status>,
    pictures: &HashMap<String, Vec<SourceArtist>>,
) -> bool {
    let read = |source: &SourceConfig| {
        settings.shows(sources, &source.id)
            && matches!(status.get(&source.id), Some(Status::Ready))
            && pictures.contains_key(&source.id)
    };
    sources.iter().all(read)
}

impl Session {
    pub fn source(&self, id: &str) -> Option<&SourceConfig> {
        self.sources.iter().find(|source| source.id == id)
    }

    /// The sources whose songs are shown: one, or all that are switched on.
    pub fn shown_sources(&self) -> impl Iterator<Item = &SourceConfig> {
        self.sources.iter().filter(|source| self.is_shown(&source.id))
    }

    pub fn is_shown(&self, id: &str) -> bool {
        self.settings.shows(&self.sources, id)
    }

    /// Whether one source is shown and there are others to switch to.
    pub fn can_switch(&self) -> bool {
        !self.settings.several_sources && self.sources.len() > 1
    }

    /// Whether a source's songs may be in the queue, shown or not.
    pub(super) fn may_play(&self, id: &str) -> bool {
        self.settings.may_play(&self.sources, id)
    }

    /// The sources that are asked who listens and which groups there are.
    pub(super) fn sources_asked(&self) -> impl Iterator<Item = &SourceConfig> {
        asked(&self.settings, &self.sources, self.current().map(|track| track.source_id.as_str()), self.group_source())
    }

    pub fn is_syncing(&self, id: &str) -> bool {
        matches!(self.status.get(id), Some(Status::Syncing))
    }

    /// How many songs a source had when it was last read.
    pub fn songs_of(&self, id: &str) -> Option<usize> {
        self.synced.get(id).map(Vec::len)
    }

    /// What to call a source. A server's address or the name one has there is
    /// only for telling two of a kind apart.
    pub fn name_of(&self, id: &str) -> String {
        match self.source(id) {
            Some(SourceConfig { kind: SourceKind::Local { .. }, .. }) => "Phone music".into(),
            Some(source) => source.name_among(&self.sources),
            None => String::new(),
        }
    }

    // ---- Which of them are shown ---------------------------------------

    /// Show this source in place of the one that is shown. What plays goes on.
    pub fn show_source(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.settings.several_sources || self.source(id).is_none() || self.shown == [id] {
            return;
        }
        self.settings.shown_source = Some(id.to_string());
        self.write_settings(cx);
        self.show_anew(cx);
    }

    /// Show all sources that are switched on together, or one at a time.
    pub fn show_several(&mut self, on: bool, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.several_sources = on, cx);
    }

    /// Other sources may be shown from now on: make the library of them, and
    /// read those it was not made of before.
    pub(super) fn show_anew(&mut self, cx: &mut Context<Self>) {
        let before = self.shown.clone();
        // What one looks at is not to vanish as the others join it.
        if self.settings.several_sources && keep_on(&mut self.sources, &before) {
            self.save_sources(cx);
        }
        // First the library: a queue that goes on by itself is filled from it.
        self.rebuild(cx);
        self.drop_hidden_songs(cx);
        if !self.settings.several_sources && self.shown != before {
            self.shown_rev += 1;
        }
        let new: Vec<SourceConfig> = self.shown_sources().filter(|source| !before.contains(&source.id)).cloned().collect();
        for source in new {
            self.catch_up(source, cx);
        }
    }

    /// Read a source that has come to be shown. Where that was done since the
    /// start, only what is fetched for none but those shown is still missing.
    fn catch_up(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        match self.status.get(&source.id) {
            Some(Status::Syncing) => {}
            Some(Status::Ready) if self.read.contains(&source.id) => {
                self.fetch_playlists(source.clone(), cx);
                self.fetch_covers(source.clone(), cx);
                if !self.artist_pictures.contains_key(&source.id) {
                    self.fetch_artists(source, cx);
                }
            }
            _ => self.sync(source, cx),
        }
    }

    // ---- Adding and removing -------------------------------------------

    fn save_sources(&mut self, cx: &mut Context<Self>) -> bool {
        let saved = config::save_sources(&self.sources);
        if let Err(err) = &saved {
            self.say(format!("Your sources could not be saved: {err:#}"), cx);
        }
        saved.is_ok()
    }

    /// Show the music kept on the phone, or read it again.
    pub fn add_phone_music(&mut self, cx: &mut Context<Self>) {
        // Android has the person say first that the app may read it.
        if let Some(answer) = phone::ask_for_music() {
            cx.spawn(async move |this, cx| {
                let may = answer.await.unwrap_or(false);
                this.update(cx, |this, cx| {
                    if may {
                        this.take_phone_music(cx);
                    } else {
                        this.say("sympHH may not read the music on this phone. You can allow it in the phone's settings, under Apps.", cx);
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        self.take_phone_music(cx);
    }

    fn take_phone_music(&mut self, cx: &mut Context<Self>) {
        if let Some(source) = self.source(PHONE_MUSIC).cloned() {
            match self.is_shown(PHONE_MUSIC) {
                true => self.sync(source, cx),
                false if self.settings.several_sources => self.enable_source(PHONE_MUSIC, true, cx),
                false => self.show_source(PHONE_MUSIC, cx),
            }
            return;
        }
        let path = self.place.music.clone();
        if let Err(err) = std::fs::create_dir_all(&path) {
            self.say(format!("The folder for music on this phone could not be made: {err}"), cx);
            return;
        }
        self.add_source(SourceConfig::new(PHONE_MUSIC.into(), SourceKind::Local { path }), cx);
    }

    fn add_source(&mut self, source: SourceConfig, cx: &mut Context<Self>) -> bool {
        let id = source.id.clone();
        self.sources.push(source);
        if !self.save_sources(cx) {
            self.sources.pop();
            return false;
        }
        // Whoever adds one wants to see what is in it.
        match self.settings.several_sources {
            true => self.show_anew(cx),
            false => self.show_source(&id, cx),
        }
        true
    }

    /// Sign in to a server and keep it as a source. `connecting` is true
    /// meanwhile; after a failure `connect_error` says why. The password is
    /// used for this and not kept. `done` is called once it is a source.
    pub fn connect(
        &mut self,
        kind: ServerKind,
        (url, username, password): (String, String, String),
        done: impl FnOnce(&mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.connecting {
            return;
        }
        self.connecting = true;
        self.connect_error = None;
        cx.notify();
        let id = config::new_id();
        let task = cx.background_executor().spawn({
            let id = id.clone();
            async move {
                let (kind, secret) = sources::connect(kind, &id, &url, &username, &password)?;
                secrets::set(&id, &secret)?;
                anyhow::Ok(kind)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.connecting = false;
                cx.notify();
                match result {
                    Ok(kind) if this.sources.iter().any(|source| source.kind == kind) => {
                        let _ = secrets::delete(&id);
                        this.connect_error = Some("This server and name are already among your sources.".into());
                    }
                    Ok(kind) => {
                        if this.add_source(SourceConfig::new(id.clone(), kind), cx) {
                            done(cx);
                        } else {
                            let _ = secrets::delete(&id);
                        }
                    }
                    Err(err) => this.connect_error = Some(format!("{err:#}")),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Switch a source on or off: whether its songs are among those of several.
    pub fn enable_source(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let Some(place) = self.sources.iter().position(|source| source.id == id) else { return };
        let was = std::mem::replace(&mut self.sources[place].enabled, on);
        if !self.save_sources(cx) {
            self.sources[place].enabled = was;
            return;
        }
        self.drop_hidden_songs(cx);
        self.rebuild(cx);
        if on && !self.is_syncing(id) {
            self.sync(self.sources[place].clone(), cx);
        }
    }

    pub fn remove_source(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(place) = self.sources.iter().position(|source| source.id == id) else { return };
        let removed = self.sources.remove(place);
        if !self.save_sources(cx) {
            self.sources.insert(place, removed);
            return;
        }
        if let Err(err) = secrets::delete(id) {
            log::warn!("deleting the secret for {id}: {err:#}");
        }
        keep::forget(&self.place, id);
        self.status.remove(id);
        self.synced.remove(id);
        self.read.remove(id);
        self.aside.remove(id);
        self.artist_pictures.remove(id);
        self.playlists.remove(id);
        self.show_anew(cx);
    }

    // ---- Reading what is in them ---------------------------------------

    /// Show each source as it was the last time, until it answers.
    pub(super) fn recall_library(&mut self, cx: &mut Context<Self>) {
        for id in self.sources.iter().map(|source| source.id.clone()).collect::<Vec<_>>() {
            if let Some(kept) = Remembered::load(&self.place, &id) {
                self.artist_pictures.insert(id.clone(), kept.artists());
                self.playlists.insert(id.clone(), kept.playlists());
                self.synced.insert(id, kept.tracks);
            }
        }
        self.rebuild(cx);
    }

    /// Write down a source as it is known now.
    fn remember(&self, id: &str, cx: &mut Context<Self>) {
        let Some(tracks) = self.synced.get(id) else { return };
        let artists = self.artist_pictures.get(id).map(Vec::as_slice).unwrap_or_default();
        let kept = Remembered::of(tracks.clone(), artists, self.playlists.get(id));
        let (place, id) = (self.place.clone(), id.to_string());
        // One at a time, or an earlier one could end up on top of a later.
        static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        cx.background_executor()
            .spawn(async move {
                let _one = WRITING.lock();
                if let Err(err) = kept.save(&place, &id) {
                    log::warn!("the library of {id} was not kept: {err:#}");
                }
            })
            .detach();
    }

    /// Read a source again in the background.
    pub fn sync(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        self.status.insert(source.id.clone(), Status::Syncing);
        cx.notify();
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::sync(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // It may have been removed meanwhile.
                if this.source(&source.id).is_none() {
                    return;
                }
                match result {
                    Ok(tracks) => {
                        log::info!("{} songs in {}", tracks.len(), source.label());
                        this.status.insert(source.id.clone(), Status::Ready);
                        // Read again each time the app comes to the front,
                        // the phone's music is nearly always as it was.
                        let again = !this.read.insert(source.id.clone());
                        let local = matches!(source.kind, SourceKind::Local { .. });
                        if local && again && this.synced.get(&source.id).is_some_and(|before| same(before, &tracks)) {
                            cx.notify();
                            return;
                        }
                        this.synced.insert(source.id.clone(), tracks);
                        this.rebuild(cx);
                        this.remember(&source.id, cx);
                        this.fetch_playlists(source.clone(), cx);
                        this.fetch_covers(source.clone(), cx);
                        this.fetch_artists(source, cx);
                    }
                    Err(err) => {
                        log::warn!("reading {}: {err:#}", source.label());
                        this.status.insert(source.id.clone(), Status::Failed(super::plainly(&format!("{err:#}"))));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Make the library anew from what each source that is shown was last read as.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let of_those_shown = |kept: &HashMap<String, Vec<Track>>| -> Vec<Track> {
            self.shown_sources().filter_map(|source| kept.get(&source.id)).flatten().cloned().collect()
        };
        self.library = Library::build_with(of_those_shown(&self.synced), of_those_shown(&self.aside));
        self.shown = self.shown_sources().map(|source| source.id.clone()).collect();
        self.library_rev += 1;
        self.renew_queue_covers(true, cx);
        self.keep_queue_covers();
        self.show_artist_pictures(cx);
        self.fetch_online_covers(cx);
        cx.notify();
    }

    fn covers_came(&mut self, cx: &mut Context<Self>) {
        // The library may have them already, from when the artists' pictures
        // were put in or it was made anew. The queue is looked at either way.
        self.library.refresh_covers();
        self.renew_queue_covers(false, cx);
        cx.notify();
    }

    /// Have queued songs shown with the cover the library has for them. One
    /// that is replaced stays until the new one is here; `asked_soon`: no
    /// cover was asked for yet.
    fn renew_queue_covers(&mut self, asked_soon: bool, cx: &mut Context<Self>) {
        let renew = |library: &Library, downloading: &HashSet<PathBuf>, queue: &mut dyn Iterator<Item = &mut Track>| {
            library.renew_covers(queue, |cover| asked_soon || downloading.contains(cover))
        };
        self.change_queue_covers(renew, cx);
    }

    /// Songs queued before their covers were here get them now.
    fn give_covers(&mut self, cover_of: impl Fn(&Track) -> Option<PathBuf>, cx: &mut Context<Self>) {
        let here = |track: &Track| track.cover.as_ref().is_some_and(|cover| cover.exists());
        let give = |track: &mut Track| {
            let found = if here(track) { None } else { cover_of(track) };
            found.map(|cover| track.cover = Some(cover)).is_some()
        };
        self.change_queue_covers(|_, _, queue| queue.fold(false, |any, track| give(track) || any), cx);
        cx.notify();
    }

    /// Change covers in the queue, and in one's own while it is put aside. If
    /// the playing song's is another then, it is shown outside the app too.
    fn change_queue_covers(
        &mut self,
        change: impl FnOnce(&Library, &HashSet<PathBuf>, &mut dyn Iterator<Item = &mut Track>) -> bool,
        cx: &mut Context<Self>,
    ) {
        let playing = |session: &Self| session.current().and_then(|track| track.cover.clone());
        let before = playing(self);
        let aside = self.company.kept_mut().into_iter().chain(self.circle.kept_mut()).flat_map(|own| &mut own.queue);
        self.covers_unkept |= change(&self.library, &self.downloading, &mut self.queue.iter_mut().chain(aside));
        if playing(self) != before {
            self.publish();
            self.update_scheme(cx);
        }
    }

    /// Have the queue written down again if its covers are others. It can be
    /// the whole library, so this is not for every few covers.
    fn keep_queue_covers(&mut self) {
        if std::mem::take(&mut self.covers_unkept) {
            self.covers_rev += 1;
        }
    }

    /// Fetch the covers and artists' pictures a server has that are not here
    /// yet, a few at a time.
    fn fetch_covers(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        if !self.is_shown(&source.id) {
            return;
        }
        let songs = self.synced.get(&source.id).into_iter().chain(self.aside.get(&source.id)).flatten();
        let mut missing: Vec<(String, PathBuf)> =
            songs.filter_map(|track| Some((track.cover_id.clone()?, track.cover.clone()?))).collect();
        missing.sort();
        missing.dedup();
        // Covers first: there are more places they show.
        let listed = self.artist_pictures.get(&source.id).map(Vec::as_slice).unwrap_or_default();
        missing.extend(wanted_pictures(&self.library, listed));
        missing.retain(|(_, path)| sources::wants_cover(path) && self.downloading.insert(path.clone()));
        // From here on it is known which are still to come.
        self.renew_queue_covers(false, cx);
        if missing.is_empty() {
            self.keep_queue_covers();
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut given_up = false;
            for batch in missing.chunks(16) {
                let task = cx.background_executor().spawn({
                    let (source, batch) = (source.clone(), batch.to_vec());
                    async move { sources::fetch_covers(&source, &batch) }
                });
                if let Err(err) = task.await {
                    log::warn!("covers of {}: {err:#}", source.label());
                    given_up = true;
                    break;
                }
                let go_on = this.update(cx, |this, cx| {
                    if this.is_shown(&source.id) {
                        this.covers_came(cx);
                        this.make_collages(cx);
                        return true;
                    }
                    // Its songs may play on, and are not in the library.
                    this.give_covers(|track| cover_among(batch, &source.id, track), cx);
                    waits_for_cover(this.queue.iter().chain(this.own_queue().0), &source.id)
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
            // Done or given up: either way they can be asked for again, and
            // the queue is kept with the covers it has now. Those that did not
            // come, though all were asked for, are not waited for any more.
            this.update(cx, |this, cx| {
                for (_, path) in &missing {
                    this.downloading.remove(path);
                }
                if !given_up {
                    this.renew_queue_covers(false, cx);
                }
                this.keep_queue_covers();
            })
            .ok();
        })
        .detach();
    }

    fn fetch_artists(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::artists(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.source(&source.id).is_none() {
                    return;
                }
                match result {
                    Ok(artists) => {
                        this.artist_pictures.insert(source.id.clone(), artists);
                        this.remember(&source.id, cx);
                        this.show_artist_pictures(cx);
                        cx.notify();
                        this.fetch_covers(source, cx);
                        this.tidy_covers(cx);
                    }
                    // The pictures known from before stay.
                    Err(err) => log::warn!("artists of {}: {err:#}", source.label()),
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_artist_pictures(&mut self, cx: &mut Context<Self>) {
        let listed: Vec<SourceArtist> =
            self.shown_sources().filter_map(|source| self.artist_pictures.get(&source.id)).flatten().cloned().collect();
        self.library.set_artist_pictures(&listed);
        self.make_collages(cx);
    }

    /// Several artists credited together are shown as a collage of theirs.
    fn make_collages(&mut self, cx: &mut Context<Self>) {
        let mut wanted = self.library.wanted_collages();
        wanted.retain(|(collage, _)| self.downloading.insert(collage.clone()));
        if wanted.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let making = cx.background_executor().spawn({
                let wanted = wanted.clone();
                async move {
                    for (collage, pictures) in &wanted {
                        if let Err(err) = sources::collage::build(pictures, collage) {
                            log::warn!("a collage was not made: {err:#}");
                        }
                    }
                }
            });
            making.await;
            this.update(cx, |this, cx| {
                for (collage, _) in &wanted {
                    this.downloading.remove(collage);
                }
                this.covers_came(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Look online for the covers of albums whose source has none.
    pub(super) fn fetch_online_covers(&mut self, cx: &mut Context<Self>) {
        self.cover_epoch += 1;
        if !self.settings.auto_fetch {
            return;
        }
        let epoch = self.cover_epoch;
        let known = |name: &str| !name.starts_with("Unknown");
        let wanted: Vec<(String, String, PathBuf)> = self
            .library
            .albums
            .iter()
            .filter(|album| album.cover.is_none() && known(&album.title) && known(&album.artist))
            .filter_map(|album| {
                let path = sources::online_cover_path(&album.artist, &album.title).ok()?;
                Some((album.artist.clone(), album.title.clone(), path))
            })
            .filter(|(_, _, path)| sources::wants_cover(path))
            .collect();
        if wanted.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for (artist, album, path) in wanted {
                // Its own server may have supplied a cover by now, or this
                // round has been overtaken by another.
                let needed = this.update(cx, |this, _| {
                    let lacks = |a: &symphh_engine::library::Album| a.cover.is_none() && a.title == album && a.artist == artist;
                    (this.cover_epoch == epoch && this.settings.auto_fetch).then(|| this.library.albums.iter().any(lacks))
                });
                match needed {
                    Ok(Some(true)) => {}
                    Ok(Some(false)) => continue,
                    _ => return,
                }
                let looking = cx.background_executor().spawn(async move { sources::fetch_online_cover(&artist, &album, &path) });
                let found = looking.await;
                let shown = this.update(cx, |this, cx| {
                    if found {
                        this.covers_came(cx);
                    }
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(sources::coverart::PAUSE).await;
            }
        })
        .detach();
    }

    /// Clear out covers that nothing shows any more.
    fn tidy_covers(&self, cx: &mut Context<Self>) {
        if !all_read(&self.settings, &self.sources, &self.status, &self.artist_pictures) {
            return;
        }
        let keep = self.covers_in_use();
        cx.background_executor()
            .spawn(async move {
                let removed = sources::prune_covers(&keep);
                if removed > 0 {
                    log::info!("cleared {removed} unused files out of the covers");
                }
            })
            .detach();
    }

    fn covers_in_use(&self) -> HashSet<PathBuf> {
        let library = &self.library;
        let songs = self.synced.values().chain(self.aside.values()).flatten().chain(&self.queue).chain(self.own_queue().0);
        let songs = songs.filter_map(|track| track.cover.as_ref());
        let albums = library.albums.iter().flat_map(|album| &album.cover_candidates);
        let artists = library.artists.iter().flat_map(|artist| artist.members.iter().flatten().chain(&artist.picture));
        let mut in_use: HashSet<PathBuf> = songs.chain(albums).chain(artists).cloned().collect();
        in_use.extend(library.wanted_collages().into_iter().map(|(collage, _)| collage));
        in_use
    }

    // ---- What the screens list -----------------------------------------

    pub fn tracks_by(&self, sort: TrackSort) -> Vec<usize> {
        let library = &self.library;
        match sort {
            TrackSort::Added => library.recent_tracks.clone(),
            // The library itself is ordered by artist, album and number.
            TrackSort::Artist => (0..library.shown_tracks).collect(),
            TrackSort::Title => {
                let mut all: Vec<usize> = (0..library.shown_tracks).collect();
                all.sort_by_cached_key(|&place| library.tracks[place].title.to_lowercase());
                all
            }
        }
    }

    pub fn albums_by(&self, sort: AlbumSort) -> Vec<usize> {
        let library = &self.library;
        match sort {
            AlbumSort::Added => library.recent_albums.clone(),
            AlbumSort::Artist => (0..library.shown_albums).collect(),
            AlbumSort::Title => {
                let mut all: Vec<usize> = (0..library.shown_albums).collect();
                all.sort_by_cached_key(|&place| library.albums[place].title.to_lowercase());
                all
            }
        }
    }

    /// Search the sources that are shown.
    pub fn search(&self, query: &str) -> Found {
        if query.trim().is_empty() {
            return Found::default();
        }
        found(&self.library, self.library.search(query))
    }

    /// The places of these songs in the library. Ones it lacks are left out.
    pub fn held(&self, keys: &[TrackKey]) -> Vec<usize> {
        keys.iter().filter_map(|key| self.library.by_key.get(key).copied()).collect()
    }

    /// Whether a song is there to be put in a playlist: in the library, or in
    /// a source that is not shown.
    pub fn has_song(&self, key: &TrackKey) -> bool {
        let of = |kept: &HashMap<String, Vec<Track>>| {
            kept.get(&key.source_id).is_some_and(|songs| songs.iter().any(|track| track.locator == key.locator))
        };
        self.library.by_key.contains_key(key) || of(&self.synced) || of(&self.aside)
    }

    /// Whether a song is one of the library's own, so that its album and its
    /// artist have a page. Those that only a playlist brought in have none, nor
    /// has one of a source that is not shown.
    pub fn is_listed(&self, key: &TrackKey) -> bool {
        self.library.by_key.get(key).is_some_and(|&place| place < self.library.shown_tracks)
    }

    // ---- Likes and playlists -------------------------------------------

    pub fn is_liked(&self, key: &TrackKey) -> bool {
        self.collections.liked.contains(key)
    }

    pub fn toggle_like(&mut self, key: TrackKey, cx: &mut Context<Self>) {
        match self.collections.liked.iter().position(|liked| *liked == key) {
            Some(place) => {
                self.collections.liked.remove(place);
            }
            None => self.collections.liked.push(key),
        }
        self.save_collections(cx);
        // The lock screen has a heart too.
        self.publish();
    }

    pub(super) fn save_collections(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = config::save_collections(&self.collections) {
            self.say(format!("Your likes and playlists could not be saved: {err:#}"), cx);
        }
        cx.notify();
    }

    /// The liked songs, newest like first.
    pub fn liked(&self) -> Vec<usize> {
        self.collections.liked.iter().rev().filter_map(|key| self.library.by_key.get(key).copied()).collect()
    }

    /// Whether to list one of your own playlists: not where all of its songs are
    /// of sources that are not shown.
    pub fn lists(&self, playlist: &Playlist) -> bool {
        self.settings.shows_list(&self.sources, &playlist.tracks)
    }

    /// Whether to offer one of your own playlists for a song of this source.
    pub fn offers(&self, playlist: &Playlist, source: &str) -> bool {
        offers(&self.settings, &self.sources, &playlist.tracks, source)
    }

    /// Your own playlists, as far as they are listed.
    pub fn own_playlists(&self) -> impl Iterator<Item = &Playlist> {
        self.collections.playlists.iter().filter(|playlist| self.lists(playlist))
    }

    /// Make a playlist, with a song in it if one is given.
    pub fn new_playlist(&mut self, name: &str, first: Option<TrackKey>, cx: &mut Context<Self>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let playlist = Playlist { id: config::new_id(), name: name.into(), tracks: first.into_iter().collect() };
        self.collections.playlists.push(playlist);
        self.save_collections(cx);
    }

    /// Put a song in one of your playlists, or take it out if it is in it.
    pub fn toggle_in_playlist(&mut self, id: &str, key: &TrackKey, cx: &mut Context<Self>) {
        let Some(playlist) = self.collections.playlists.iter_mut().find(|playlist| playlist.id == id) else { return };
        if playlist.tracks.contains(key) {
            playlist.tracks.retain(|held| held != key);
        } else {
            playlist.tracks.push(key.clone());
        }
        self.save_collections(cx);
    }

    /// Whether a source can be asked for playlists.
    fn has_playlists(&self, id: &str) -> bool {
        self.is_shown(id) && self.source(id).is_some_and(|source| matches!(source.kind, SourceKind::Subsonic { .. }))
    }

    fn fetch_playlists(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        if !self.has_playlists(&source.id) || !self.fetching.insert(source.id.clone()) {
            return;
        }
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::playlists(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&source.id);
                cx.notify();
                if !this.is_shown(&source.id) {
                    return;
                }
                let kept = this.playlists.entry(source.id.clone()).or_default();
                match result {
                    Ok(lists) => {
                        kept.songs.retain(|id, _| lists.iter().any(|list| list.id == *id));
                        kept.lists = lists;
                        kept.error = None;
                        this.remember(&source.id, cx);
                    }
                    Err(err) => kept.error = Some(format!("{err:#}")),
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn is_fetching_playlist(&self, source: &str, id: &str) -> bool {
        self.fetching.contains(&format!("{source}\n{id}"))
    }

    /// Ask a server for the songs of one of its playlists. To be called when
    /// it is opened; what is known from before shows meanwhile.
    pub fn open_server_playlist(&mut self, source: &str, id: &str, cx: &mut Context<Self>) {
        if !self.has_playlists(source) {
            return;
        }
        let Some(source) = self.source(source).cloned() else { return };
        let asked = format!("{}\n{id}", source.id);
        if !self.fetching.insert(asked.clone()) {
            return;
        }
        cx.notify();
        let id = id.to_string();
        let task = cx.background_executor().spawn({
            let (source, id) = (source.clone(), id.clone());
            async move { sources::playlist(&source, &id) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&asked);
                cx.notify();
                if !this.is_shown(&source.id) {
                    return;
                }
                let kept = this.playlists.entry(source.id.clone()).or_default();
                match result {
                    Ok(Some((info, tracks))) => {
                        kept.songs.insert(id, tracks.iter().map(Track::key).collect());
                        match kept.lists.iter_mut().find(|list| list.id == info.id) {
                            Some(list) => *list = info,
                            None => kept.lists.push(info),
                        }
                        // Songs the library has not seen join it, set aside
                        // where they are of a library that is left out.
                        let new = unknown_tracks(&this.library.by_key, &tracks);
                        if !new.is_empty() {
                            let apart = !source.hidden_libraries.is_empty();
                            let shelf = if apart { &mut this.aside } else { &mut this.synced };
                            shelf.entry(source.id.clone()).or_default().extend(new);
                            this.rebuild(cx);
                            this.fetch_covers(source.clone(), cx);
                        }
                        this.remember(&source.id, cx);
                    }
                    Ok(None) => {
                        kept.lists.retain(|list| list.id != id);
                        kept.songs.remove(&id);
                    }
                    // Its songs are known from before, perhaps. Then they do.
                    Err(err) if kept.songs.contains_key(&id) => log::warn!("a playlist: {err:#}"),
                    Err(err) => this.say(format!("The playlist could not be loaded: {err:#}"), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// The songs of a server's playlist, or nothing until they were fetched.
    pub fn server_playlist(&self, source: &str, id: &str) -> Option<Vec<usize>> {
        let kept: &ServerPlaylists = self.playlists.get(source)?;
        Some(self.held(kept.songs.get(id)?))
    }

    /// Count how much disk the songs kept from servers take.
    pub fn count_cache(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async { sources::song_cache_used() });
        cx.spawn(async move |this, cx| {
            let used = task.await;
            this.update(cx, |this, cx| {
                this.cache_used = Some(used);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// What a search says besides songs. An album is found when every song of it
/// is, since then it was its own name or its artist's that fitted, in
/// whichever script; and an artist when every album of theirs is.
fn found(library: &Library, tracks: Vec<usize>) -> Found {
    let hit: HashSet<usize> = tracks.iter().copied().collect();
    let whole: HashSet<usize> = (0..library.shown_albums)
        .filter(|&album| {
            let songs = &library.albums[album].tracks;
            !songs.is_empty() && songs.iter().all(|song| hit.contains(song))
        })
        .collect();
    // In the order the songs were found in, the best first.
    let mut seen = HashSet::new();
    let albums = tracks
        .iter()
        .filter_map(|&song| library.album_of.get(song).copied())
        .filter(|album| whole.contains(album) && seen.insert(*album))
        .collect();
    let artists = library
        .artists
        .iter()
        .enumerate()
        .filter(|(_, artist)| !artist.albums.is_empty() && artist.albums.iter().all(|album| whole.contains(album)))
        .map(|(place, _)| place)
        .collect();
    Found { tracks, albums, artists }
}

/// The pictures a source has of artists the library shows, each once.
fn wanted_pictures(library: &Library, listed: &[SourceArtist]) -> Vec<(String, PathBuf)> {
    let shown: HashSet<&PathBuf> = library.artists.iter().flat_map(|artist| artist.members.iter().flatten()).collect();
    let mut wanted: Vec<(String, PathBuf)> = listed
        .iter()
        .filter_map(|artist| Some((artist.picture_id.clone()?, artist.picture.clone()?)))
        .filter(|(_, path)| shown.contains(path))
        .collect();
    wanted.sort();
    wanted.dedup();
    wanted
}

/// The songs of a server's playlist that the library does not hold, each once.
fn unknown_tracks(known: &HashMap<TrackKey, usize>, entries: &[Track]) -> Vec<Track> {
    let mut seen = HashSet::new();
    let new = |track: &&Track| {
        let key = track.key();
        !known.contains_key(&key) && seen.insert(key)
    };
    entries.iter().filter(new).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphh_engine::library::Locator;

    fn track(title: &str, artist: &str, album: &str) -> Track {
        Track {
            source_id: "s".into(),
            locator: Locator::Subsonic(format!("{artist}/{album}/{title}")),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            disc: 1,
            number: 1,
            secs: 100,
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

    fn source(id: &str, on: bool) -> SourceConfig {
        let kind = SourceKind::Subsonic { url: format!("https://{id}.example"), username: "me".into() };
        SourceConfig { enabled: on, ..SourceConfig::new(id.into(), kind) }
    }

    #[test]
    fn covers_are_cleared_out_only_while_every_source_is_shown_and_read() {
        let sources = [source("a", true), source("b", true)];
        let mut status: HashMap<String, Status> = ["a", "b"].map(|id| (id.to_string(), Status::Ready)).into();
        let pictures: HashMap<String, Vec<SourceArtist>> = ["a", "b"].map(|id| (id.to_string(), Vec::new())).into();
        let mut settings = Settings::default();
        assert!(!all_read(&settings, &sources, &status, &pictures), "the covers of the other one look unused");
        assert!(all_read(&settings, &sources[..1], &status, &pictures), "there is no other");
        settings.several_sources = true;
        assert!(all_read(&settings, &sources, &status, &pictures));
        assert!(!all_read(&settings, &[source("a", true), source("b", false)], &status, &pictures), "one is off");
        assert!(!all_read(&settings, &sources, &status, &HashMap::new()), "the artists are yet to come");
        status.insert("b".into(), Status::Syncing);
        assert!(!all_read(&settings, &sources, &status, &pictures));
    }

    #[test]
    fn the_sources_of_the_song_and_of_the_group_are_asked_as_well() {
        let sources = ["a", "b", "c"].map(|id| source(id, true));
        let of = |settings: &Settings, song, group| -> String {
            asked(settings, &sources, song, group).map(|source| source.id.as_str()).collect()
        };
        let mut settings = Settings { shown_source: Some("b".into()), ..Default::default() };
        assert_eq!(of(&settings, None, None), "b");
        assert_eq!(of(&settings, Some("b"), None), "b", "once is enough");
        assert_eq!(of(&settings, Some("a"), None), "ab", "somebody may listen along with that song");
        assert_eq!(of(&settings, Some("a"), Some("c")), "abc");
        settings.several_sources = true;
        assert_eq!(of(&settings, Some("a"), None), "abc");
    }

    #[test]
    fn the_queue_goes_on_with_the_source_it_is_of_whatever_is_looked_at() {
        let of = |source: &str, title: &str| Track { source_id: source.into(), ..track(title, "Aru", "Harbour") };
        let synced: HashMap<String, Vec<Track>> =
            [("a".into(), vec![of("a", "Night"), of("a", "Day")]), ("b".into(), vec![of("b", "Else")])].into();
        let (shown, playing) = (Library::build(synced["b"].clone()), of("a", "Night"));
        let titles = |settings: &Settings, song: Option<&Track>| -> Vec<String> {
            goes_on_with(settings, &shown, &synced, song).iter().map(|track| track.title.clone()).collect()
        };
        let mut settings = Settings { shown_source: Some("b".into()), ..Default::default() };
        assert_eq!(titles(&settings, Some(&playing)), ["Night", "Day"]);
        assert_eq!(titles(&settings, Some(&of("b", "Else"))), ["Else"]);
        assert_eq!(titles(&settings, None), ["Else"], "nothing was on");
        assert!(titles(&settings, Some(&of("c", "New"))).is_empty(), "nothing is known of its source");
        settings.several_sources = true;
        assert_eq!(titles(&settings, Some(&playing)), ["Else"], "all that is shown together");
    }

    #[test]
    fn a_song_of_another_source_is_offered_the_playlists_listed_there() {
        let sources = ["a", "b"].map(|id| source(id, true));
        let song = |source: &str| TrackKey { source_id: source.into(), locator: Locator::Subsonic("1".into()) };
        let mut settings = Settings { shown_source: Some("b".into()), ..Default::default() };
        let of = |settings: &Settings, list: &[TrackKey]| ["a", "b"].map(|id| offers(settings, &sources, list, id));
        assert_eq!(of(&settings, &[song("a")]), [true, false]);
        assert_eq!(of(&settings, &[song("b")]), [false, true]);
        assert_eq!(of(&settings, &[song("a"), song("b")]), [true, true]);
        assert_eq!(of(&settings, &[]), [true, true], "a new one is for any song");
        settings.several_sources = true;
        assert_eq!(of(&settings, &[song("a")]), [true, true]);
    }

    #[test]
    fn the_queue_gets_the_covers_of_a_source_that_is_not_shown() {
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let covers = [("1".to_string(), here.clone()), ("2".to_string(), here.join("not-there"))];
        let of = |source: &str, id: &str, cover: Option<&PathBuf>| Track {
            source_id: source.into(),
            cover_id: Some(id.into()),
            cover: cover.cloned(),
            ..track("Night", "Aru", "Harbour")
        };
        assert_eq!(cover_among(&covers, "a", &of("a", "1", None)), Some(here.clone()));
        assert_eq!(cover_among(&covers, "a", &of("a", "2", None)), None, "it did not come after all");
        assert_eq!(cover_among(&covers, "a", &of("b", "1", None)), None, "another server's first one");

        assert!(waits_for_cover(&[of("a", "1", Some(&here)), of("a", "2", None)], "a"));
        assert!(waits_for_cover(&[of("a", "2", Some(&covers[1].1))], "a"), "known, and not here");
        assert!(!waits_for_cover(&[of("a", "1", Some(&here)), of("b", "2", None)], "a"));
        assert!(!waits_for_cover(&[track("Night", "Aru", "Harbour")], "s"), "it has none");
    }

    #[test]
    fn what_was_shown_stays_when_the_others_join_it() {
        let mut sources = [source("a", false), source("b", true), source("c", false)];
        assert!(keep_on(&mut sources, &["a".into()]));
        assert_eq!(sources.each_ref().map(|source| source.enabled), [true, true, false], "the other one stays off");
        assert!(!keep_on(&mut sources, &["a".into()]), "nothing to save");
    }

    #[test]
    fn a_search_finds_albums_and_artists_by_their_own_names() {
        let library = Library::build(vec![
            track("Night", "Aru", "Harbour"),
            track("Day", "Aru", "Harbour"),
            track("Harbour lights", "Bee", "Other"),
            track("Else", "Bee", "Other"),
        ]);
        let titles = |found: &Found| -> Vec<String> { found.albums.iter().map(|&a| library.albums[a].title.clone()).collect() };
        let names = |found: &Found| -> Vec<String> { found.artists.iter().map(|&a| library.artists[a].name.clone()).collect() };

        let by_album = found(&library, library.search("harbour"));
        assert_eq!(by_album.tracks.len(), 3);
        assert_eq!(titles(&by_album), ["Harbour"], "not the album that only has a song of that name");

        let by_artist = found(&library, library.search("bee"));
        assert_eq!((titles(&by_artist), names(&by_artist)), (vec!["Other".to_string()], vec!["Bee".to_string()]));
    }

    #[test]
    fn a_playlists_unknown_songs_come_in_once() {
        let library = Library::build(vec![track("Night", "Aru", "Harbour")]);
        let new = unknown_tracks(
            &library.by_key,
            &[track("Night", "Aru", "Harbour"), track("New", "Aru", "Next"), track("New", "Aru", "Next")],
        );
        assert_eq!(new.iter().map(|track| track.title.as_str()).collect::<Vec<_>>(), ["New"]);
    }
}

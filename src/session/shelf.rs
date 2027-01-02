//! The sources, and the library, likes and playlists made of them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::Context;
use symphh_engine::config::{self, SourceConfig, SourceKind};
use symphh_engine::library::{Found, Library, SourceArtist, Track, TrackKey};
use symphh_engine::secrets;
use symphh_engine::shelf_store::{self, Shelf};
use symphh_engine::sources::{self, ServerKind};

use super::keep;
use super::{PHONE_MUSIC, ServerPlaylists, Session, Status};
use crate::phone;

/// Whether these are the same songs, with the same in them.
fn same(before: &[Track], now: &[Track]) -> bool {
    let told = |track: &Track| serde_json::to_string(track).ok();
    before.len() == now.len() && before.iter().zip(now).all(|(before, now)| told(before) == told(now))
}

impl Session {
    pub fn source(&self, id: &str) -> Option<&SourceConfig> {
        self.sources.iter().find(|source| source.id == id)
    }

    /// The sources whose songs are shown.
    pub fn sources_on(&self) -> impl Iterator<Item = &SourceConfig> {
        self.sources.iter().filter(|source| source.enabled)
    }

    pub fn is_on(&self, id: &str) -> bool {
        self.source(id).is_some_and(|source| source.enabled)
    }

    pub fn is_syncing(&self, id: &str) -> bool {
        matches!(self.status.get(id), Some(Status::Syncing))
    }

    /// How many songs a source had when it was last read.
    pub fn songs_of(&self, id: &str) -> Option<usize> {
        self.synced.get(id).map(Vec::len)
    }

    /// What to call a source. A server's address is only for telling two of a
    /// kind apart.
    pub fn name_of(&self, id: &str) -> String {
        let Some(source) = self.source(id) else { return String::new() };
        let kind = std::mem::discriminant(&source.kind);
        let alone = self.sources.iter().filter(|other| std::mem::discriminant(&other.kind) == kind).count() < 2;
        let name = match source.kind {
            SourceKind::Local { .. } => return "Phone music".into(),
            SourceKind::Subsonic { .. } => "Subsonic",
            SourceKind::Jellyfin { .. } => "Jellyfin",
        };
        if alone { name.into() } else { source.host().unwrap_or_else(|| name.into()) }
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
            if source.enabled { self.sync(source, cx) } else { self.enable_source(PHONE_MUSIC, true, cx) }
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
        self.sources.push(source.clone());
        if !self.save_sources(cx) {
            self.sources.pop();
            return false;
        }
        self.sync(source, cx);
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

    /// Show or hide a source's songs.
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
        shelf_store::forget(&keep::library(&self.place), id);
        self.status.remove(id);
        self.synced.remove(id);
        self.read.remove(id);
        self.read_at.remove(id);
        self.aside.remove(id);
        self.libraries.remove(id);
        self.chosen.remove(id);
        self.artist_pictures.remove(id);
        self.playlists.remove(id);
        self.drop_hidden_songs(cx);
        self.rebuild(cx);
    }

    // ---- The libraries of a server -------------------------------------

    /// Ask a server which libraries it has. What is known of them, or why they
    /// could not be had, is in `libraries` afterwards.
    pub fn fetch_libraries(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.source(id).filter(|source| source.has_libraries()).cloned() else { return };
        let asked = format!("{id}\n\nlibraries");
        if !self.fetching.insert(asked.clone()) {
            return;
        }
        // Asked once more after a failure, it is on its way again.
        if matches!(self.libraries.get(id), Some(Err(_))) {
            self.libraries.remove(id);
        }
        cx.notify();
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::libraries(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&asked);
                if this.source(&source.id).is_some() {
                    this.libraries.insert(source.id, result.map_err(|err| super::plainly(&format!("{err:#}"))));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether this is the only library of a server whose songs are shown.
    pub fn is_last_library(&self, id: &str, library: &str) -> bool {
        let (Some(source), Some(Ok(all))) = (self.source(id), self.libraries.get(id)) else { return false };
        // One that was hidden may be gone from the server since.
        let mut shown = all.iter().filter(|one| !source.hidden_libraries.contains(&one.id));
        shown.next().is_some_and(|one| one.id == library) && shown.next().is_none()
    }

    /// Show the songs of one of a server's libraries, or leave them out. They
    /// do not say which library they are of, so the server is read again. One
    /// library stays: without any, the whole server is to be switched off.
    pub fn show_library(&mut self, id: &str, library: &str, on: bool, cx: &mut Context<Self>) {
        let Some(place) = self.sources.iter().position(|source| source.id == id) else { return };
        if !on && self.is_last_library(id, library) {
            return;
        }
        let hidden = &mut self.sources[place].hidden_libraries;
        let was = hidden.clone();
        hidden.retain(|other| other != library);
        if !on {
            hidden.push(library.into());
        }
        if !self.save_sources(cx) {
            self.sources[place].hidden_libraries = was;
            return;
        }
        self.chosen.insert(id.into());
        // What is kept is of the libraries chosen before, also after a restart.
        self.read_at.remove(id);
        self.remember(id, cx);
        self.sync(self.sources[place].clone(), cx);
    }

    // ---- Reading what is in them ---------------------------------------

    /// Show each source as it was the last time, until it answers.
    pub(super) fn recall_library(&mut self, cx: &mut Context<Self>) {
        let sources = self.sources.iter().map(|source| (source.id.clone(), !source.hidden_libraries.is_empty()));
        for (id, hides_some) in sources.collect::<Vec<_>>() {
            if let Some(kept) = shelf_store::load(&keep::library(&self.place), &id) {
                // It was not read any more after its libraries were chosen.
                if hides_some && kept.read_at == 0 {
                    self.chosen.insert(id.clone());
                }
                self.artist_pictures.insert(id.clone(), kept.artists);
                self.playlists.insert(id.clone(), keep::from_kept(kept.playlists));
                self.read_at.insert(id.clone(), kept.read_at);
                self.synced.insert(id, kept.tracks);
            }
        }
        self.rebuild(cx);
    }

    /// Write down a source as it is known now.
    fn remember(&self, id: &str, cx: &mut Context<Self>) {
        let Some(tracks) = self.synced.get(id) else { return };
        let shelf = Shelf {
            read_at: self.read_at.get(id).copied().unwrap_or_default(),
            tracks: tracks.clone(),
            artists: self.artist_pictures.get(id).cloned().unwrap_or_default(),
            playlists: self.playlists.get(id).map(keep::to_keep).unwrap_or_default(),
        };
        // Or an earlier one could end up on top of a later, or come back once
        // the source was removed.
        let turn = shelf_store::turn(&keep::library(&self.place), id);
        let id = id.to_string();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = shelf_store::save(&turn, &shelf) {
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
            this.update(cx, |this, cx| this.was_read(source, result, cx)).ok();
        })
        .detach();
    }

    /// What came of reading a source. Where it could not be read, what is
    /// known of it from before stays.
    fn was_read(&mut self, source: SourceConfig, result: anyhow::Result<Vec<Track>>, cx: &mut Context<Self>) {
        // It may have been removed meanwhile. Where other libraries of it were
        // chosen, it is being read once more.
        if self.source(&source.id).is_none_or(|now| now.hidden_libraries != source.hidden_libraries) {
            return;
        }
        cx.notify();
        match result {
            Ok(tracks) => {
                log::info!("{} songs in {}", tracks.len(), source.label());
                self.status.insert(source.id.clone(), Status::Ready);
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
                self.read_at.insert(source.id.clone(), now.as_secs() as i64);
                // Read again each time the app comes to the front, the phone's
                // music is nearly always as it was.
                let again = !self.read.insert(source.id.clone());
                let local = matches!(source.kind, SourceKind::Local { .. });
                if local && again && self.synced.get(&source.id).is_some_and(|before| same(before, &tracks)) {
                    return;
                }
                let before = self.synced.insert(source.id.clone(), tracks);
                if source.hidden_libraries.is_empty() {
                    self.aside.remove(&source.id);
                }
                let chosen = self.chosen.remove(&source.id);
                let gone = chosen.then(|| self.leave_out(&source.id, before.unwrap_or_default()));
                self.rebuild(cx);
                // After that, or the queue could go on with songs that went.
                if let Some(gone) = gone {
                    self.drop_left_out(&gone, cx);
                }
                self.remember(&source.id, cx);
                self.fetch_playlists(source.clone(), cx);
                self.fetch_covers(source.clone(), cx);
                self.fetch_artists(source, cx);
            }
            Err(err) => {
                log::warn!("reading {}: {err:#}", source.label());
                self.status.insert(source.id.clone(), Status::Failed(super::plainly(&format!("{err:#}"))));
            }
        }
    }

    /// Other libraries of a server were chosen, and it was read. Those of its
    /// songs `before` that are not in it now are of one that is left out, and
    /// are to go from the queue. They stay known where a playlist of the server
    /// has them: that still plays them.
    fn leave_out(&mut self, id: &str, before: Vec<Track>) -> HashSet<TrackKey> {
        let now: HashSet<TrackKey> = self.synced.get(id).into_iter().flatten().map(Track::key).collect();
        let mut gone: HashMap<TrackKey, Track> = before.into_iter().map(|track| (track.key(), track)).collect();
        gone.retain(|key, _| !now.contains(key));
        self.stay_queued(&now);
        let left_out = gone.keys().cloned().collect();
        let listed = self.playlists.get(id).into_iter().flat_map(|playlists| playlists.songs.values()).flatten();
        let listed: Vec<Track> = listed.filter_map(|key| gone.remove(key)).collect();
        if !listed.is_empty() {
            self.aside.entry(id.into()).or_default().extend(listed);
        }
        left_out
    }

    /// Make the library anew from what each source that is on was last read as.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let of_those_on = |kept: &HashMap<String, Vec<Track>>| -> Vec<Track> {
            self.sources_on().filter_map(|source| kept.get(&source.id)).flatten().cloned().collect()
        };
        self.library = Library::build_with(of_those_on(&self.synced), of_those_on(&self.aside));
        self.library_rev += 1;
        self.show_artist_pictures(cx);
        self.fetch_online_covers(cx);
        cx.notify();
    }

    fn covers_came(&mut self, cx: &mut Context<Self>) {
        if !self.library.refresh_covers() {
            return;
        }
        // Songs queued before their covers were here.
        let mut playing = false;
        let library = &self.library;
        let adopt = |track: &mut Track| {
            if track.cover.as_ref().is_some_and(|cover| cover.exists()) {
                return false;
            }
            let known = library.by_key.get(&track.key()).and_then(|song| library.cover_of(*song));
            track.cover = known.cloned().or(track.cover.take());
            known.is_some()
        };
        for (place, track) in self.queue.iter_mut().enumerate() {
            playing |= adopt(track) && place == self.at;
        }
        for track in self.company.kept_mut().into_iter().flat_map(|own| &mut own.queue) {
            adopt(track);
        }
        if playing {
            self.publish();
            self.update_scheme(cx);
        }
        cx.notify();
    }

    /// Fetch the covers and artists' pictures a server has that are not here
    /// yet, a few at a time.
    fn fetch_covers(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        if !self.is_on(&source.id) {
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
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for batch in missing.chunks(16) {
                let task = cx.background_executor().spawn({
                    let (source, batch) = (source.clone(), batch.to_vec());
                    async move { sources::fetch_covers(&source, &batch) }
                });
                if let Err(err) = task.await {
                    log::warn!("covers of {}: {err:#}", source.label());
                    break;
                }
                let go_on = this.update(cx, |this, cx| {
                    let on = this.is_on(&source.id);
                    if on {
                        this.covers_came(cx);
                        this.make_collages(cx);
                    }
                    on
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
            // Done or given up: either way they can be asked for again.
            this.update(cx, |this, _| {
                for (_, path) in &missing {
                    this.downloading.remove(path);
                }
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
                        this.ask_about_unlisted(cx);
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
            self.sources_on().filter_map(|source| self.artist_pictures.get(&source.id)).flatten().cloned().collect();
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

    /// Clear out covers that nothing shows any more. Only when every source is
    /// on and was read: otherwise what one of them needs looks left over.
    fn tidy_covers(&self, cx: &mut Context<Self>) {
        let read = |source: &SourceConfig| {
            source.enabled
                && matches!(self.status.get(&source.id), Some(Status::Ready))
                && self.artist_pictures.contains_key(&source.id)
        };
        if !self.sources.iter().all(read) {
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
        let songs = self.synced.values().chain(self.aside.values()).flatten();
        let songs = songs.chain(self.queue.iter().chain(self.own_queue().0).map(|song| &**song));
        let songs = songs.filter_map(|track| track.cover.as_ref());
        let albums = library.albums.iter().flat_map(|album| &album.cover_candidates);
        let artists = library.artists.iter().flat_map(|artist| artist.members.iter().flatten().chain(&artist.picture));
        let mut in_use: HashSet<PathBuf> = songs.chain(albums).chain(artists).cloned().collect();
        in_use.extend(library.wanted_collages().into_iter().map(|(collage, _)| collage));
        in_use
    }

    // ---- What the screens list -----------------------------------------

    /// Search every source that is on.
    pub fn search(&self, query: &str) -> Found {
        self.library.found(query)
    }

    /// The places of these songs in the library. Ones it lacks are left out.
    pub fn held(&self, keys: &[TrackKey]) -> Vec<usize> {
        keys.iter().filter_map(|key| self.library.by_key.get(key).copied()).collect()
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

    /// Whether a source can be asked for playlists.
    fn has_playlists(&self, id: &str) -> bool {
        self.source(id).is_some_and(|source| source.enabled && matches!(source.kind, SourceKind::Subsonic { .. }))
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
                if !this.is_on(&source.id) {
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
                if !this.is_on(&source.id) {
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
                            let apart = this.source(&source.id).is_some_and(|now| !now.hidden_libraries.is_empty());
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
pub mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Library, Track, unknown_tracks};
    use gpui_kit::Context;
    use symphh_engine::config::{self, Repeat, SourceConfig, SourceKind};
    use symphh_engine::library::{Found, Locator};
    use symphh_engine::shelf_store;
    use symphh_engine::sources::subsonic::ServerLibrary;

    use crate::session::along::tests::{along_with_sam, server};
    use crate::session::tests::with_session;
    use crate::session::{Session, Status, keep};

    pub fn track(title: &str, artist: &str, album: &str) -> Track {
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

    #[test]
    fn a_search_finds_albums_and_artists_by_their_own_names() {
        with_session("search", |session, _| {
            session.library = Library::build(vec![
                track("Night", "Aru", "Harbour"),
                track("Day", "Aru", "Harbour"),
                track("Harbour lights", "Beyoncé", "Other"),
                track("Else", "Beyoncé", "Other"),
                track("が", "Aru", "Harbour"),
            ]);
            let library = &session.library;
            let albums = |words: &str| -> Vec<&str> {
                session.search(words).albums.iter().map(|&place| library.albums[place].title.as_str()).collect()
            };
            let artists = |words: &str| -> Vec<&str> {
                session.search(words).artists.iter().map(|&place| library.artists[place].name.as_str()).collect()
            };
            let songs = |words: &str| -> Vec<&str> {
                session.search(words).tracks.iter().map(|&place| library.tracks[place].title.as_str()).collect()
            };
            assert_eq!(albums("harbour"), ["Harbour"], "not the album that only has a song of that name");
            assert_eq!(songs("harbour")[0], "Harbour lights", "a title before the album of other songs");
            assert_eq!((albums("beyonce"), artists("beyonce")), (vec!["Other"], vec!["Beyoncé"]));
            assert_eq!(songs("beyonce else"), ["Else"], "one word of the artist, one of the title");
            assert_eq!((songs("が"), songs("か").is_empty()), (vec!["が"], true));
            assert_eq!(session.search("  "), Found::default());
        });
    }

    /// As the released app has written it.
    const KEPT: &str = r#"{"tracks":[{"source_id":"s","locator":{"File":"/there/is/no/a.mp3"},"title":"Night","artist":"Aru",
        "album":"Harbour","album_artist":"Aru","disc":1,"number":1,"secs":60,"added":0,"cover":null,"cover_id":null,
        "bitrate":320,"format":"MP3","bit_depth":null,"sample_rate":44100,"gain_track":null,"gain_album":-3.5,"year":1999}],
        "artists":[{"name":"Aru","id":"7","picture_id":null,"picture":null}],"playlists":[{"id":"p","name":"Late","songs":1,
        "smart":false,"tracks":[{"source_id":"s","locator":{"File":"/there/is/no/a.mp3"}}]}]}"#;

    /// A source of that, which has yet to be read in this run.
    fn kept(session: &mut Session) -> SourceConfig {
        let folder = keep::library(&session.place);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("s.json"), KEPT).unwrap();
        let source = SourceConfig::new("s".into(), SourceKind::Local { path: "/there/is/no".into() });
        session.sources.push(source.clone());
        source
    }

    #[test]
    fn what_a_source_had_is_there_until_it_is_read_and_when_it_cannot_be() {
        with_session("shelf-kept", |session, cx| {
            let source = kept(session);
            session.recall_library(cx);
            let titles = |session: &Session| session.library.tracks.iter().map(|track| track.title.clone()).collect::<Vec<_>>();
            assert_eq!(titles(session), ["Night"]);
            assert_eq!(session.server_playlist("s", "p"), Some(vec![0]));
            assert_eq!(session.artist_pictures["s"][0].id.as_deref(), Some("7"));
            assert!(!session.read.contains("s"), "it was not read in this run");

            session.was_read(source.clone(), Err(anyhow::anyhow!("Could not reach it")), cx);
            assert_eq!((titles(session), &session.status["s"]), (vec!["Night".into()], &Status::Failed("Could not reach it".into())));
            assert!(!session.read.contains("s"));

            session.was_read(source, Ok(vec![track("Day", "Aru", "Harbour")]), cx);
            assert_eq!((titles(session), session.read.contains("s")), (vec!["Day".to_string()], true));
            // It is written down on another thread, with the playlists.
            let folder = keep::library(&session.place);
            let written = (0..500).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                shelf_store::load(&folder, "s").filter(|shelf| shelf.tracks[0].title == "Day")
            });
            let shelf = written.expect("it was kept");
            assert!(shelf.read_at > 1_790_000_000);
            assert_eq!((shelf.playlists.len(), shelf.artists.len()), (1, 1));
        });
    }

    #[test]
    fn a_source_removed_while_it_is_read_leaves_nothing() {
        with_session("shelf-removed", |session, cx| {
            let source = kept(session);
            session.recall_library(cx);
            // One is still being written down as it goes.
            session.was_read(source.clone(), Ok(vec![track("Day", "Aru", "Harbour")]), cx);
            session.remove_source("s", cx);
            session.was_read(source, Ok(vec![track("Late", "Aru", "Harbour")]), cx);
            assert!(session.library.tracks.is_empty() && session.songs_of("s").is_none());
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(std::fs::read_dir(keep::library(&session.place)).unwrap().count(), 0);
        });
    }

    #[test]
    fn a_kept_source_that_is_damaged_is_read_anew() {
        with_session("shelf-damaged", |session, cx| {
            kept(session);
            let file = keep::library(&session.place).join("s.json");
            std::fs::write(&file, &KEPT[..200]).unwrap();
            session.recall_library(cx);
            assert!(session.library.tracks.is_empty());
            assert!(!file.exists() && file.with_extension("json.broken").exists(), "the next one takes its place");
        });
    }

    /// A server with two libraries, that was read: two songs of the first, and
    /// two of the second.
    fn two_libraries(session: &mut Session, cx: &mut Context<Session>) -> Vec<Track> {
        let songs: Vec<Track> = ["a1", "a2", "b1", "b2"].map(|title| track(title, "Aru", "Harbour")).to_vec();
        session.sources.push(server("s"));
        session.libraries.insert("s".into(), Ok(vec![library("1"), library("2")]));
        session.was_read(server("s"), Ok(songs.clone()), cx);
        songs
    }

    fn library(id: &str) -> ServerLibrary {
        ServerLibrary { id: id.into(), name: format!("Library {id}") }
    }

    fn shown(session: &Session) -> Vec<&str> {
        session.library.tracks[..session.library.shown_tracks].iter().map(|track| track.title.as_str()).collect()
    }

    #[test]
    fn a_librarys_songs_go_and_come_back() {
        with_session("libraries", |session, cx| {
            let songs = two_libraries(session, cx);
            let keys: Vec<_> = songs.iter().map(Track::key).collect();
            session.collections.liked = vec![keys[3].clone()];
            session.playlists.entry("s".into()).or_default().songs.insert("p".into(), vec![keys[0].clone(), keys[2].clone()]);
            session.queue = [0, 2, 3, 1, 3].map(|song: usize| songs[song].clone().into()).to_vec();
            (session.at, session.asked) = (1, 2);

            session.show_library("s", "2", false, cx);
            assert_eq!(session.sources[0].hidden_libraries, ["2"]);
            assert_eq!(config::load_sources().unwrap(), session.sources, "it is kept");
            assert!(session.is_syncing("s"));
            // It was being read before, and that answer has all in it.
            session.was_read(server("s"), Ok(songs[1..].to_vec()), cx);
            assert_eq!(shown(session), ["a1", "a2", "b1", "b2"]);
            assert!(session.is_syncing("s"), "the one that counts is on its way");

            session.was_read(session.sources[0].clone(), Ok(songs[..2].to_vec()), cx);
            assert_eq!(shown(session), ["a1", "a2"]);
            let queued: Vec<&str> = session.queue.iter().map(|song| song.title.as_str()).collect();
            assert_eq!((queued, session.at, session.asked), (vec!["a1", "b1", "a2"], 1, 1), "the one that is on stays");
            assert_eq!(session.server_playlist("s", "p").map(|songs| songs.len()), Some(2), "its playlist still plays it");
            assert!(session.liked().is_empty() && session.collections.liked.len() == 1, "the like is kept");
            let folder = keep::library(&session.place);
            let written = (0..500).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                shelf_store::load(&folder, "s").filter(|shelf| shelf.tracks.len() == 2)
            });
            assert!(written.is_some(), "what is kept of it follows");

            session.show_library("s", "2", true, cx);
            session.was_read(server("s"), Ok(songs.clone()), cx);
            assert_eq!(shown(session), ["a1", "a2", "b1", "b2"]);
            assert_eq!((session.liked().len(), session.queue.len(), session.aside.len()), (1, 3, 0));
        });
    }

    #[test]
    fn a_song_of_a_library_left_out_is_heard_once_and_not_again() {
        with_session("libraries-round", |session, cx| {
            let songs = two_libraries(session, cx);
            let queue = |session: &Session| session.queue.iter().map(|song| song.title.clone()).collect::<Vec<_>>().join(" ");
            let choose = |session: &mut Session, on: bool, cx: &mut Context<Session>| {
                session.show_library("s", "2", on, cx);
                let there = if on { &songs[..] } else { &songs[..2] };
                session.was_read(session.sources[0].clone(), Ok(there.to_vec()), cx);
            };
            session.settings.playback.repeat = Repeat::All;
            session.queue = [0, 2, 1].map(|song: usize| songs[song].clone().into()).to_vec();
            session.at = 1;
            choose(session, false, cx);
            assert_eq!((queue(session).as_str(), session.at), ("a1 b1 a2", 1), "it plays to its end");
            session.next(cx);
            assert_eq!((queue(session).as_str(), session.at), ("a1 a2", 1));
            assert_eq!(session.follower(true), Some(0));

            // Shown again while it is still on, it stays.
            choose(session, true, cx);
            session.queue = [2, 0, 1].map(|song: usize| songs[song].clone().into()).to_vec();
            session.at = 0;
            choose(session, false, cx);
            choose(session, true, cx);
            session.next(cx);
            assert_eq!((queue(session).as_str(), session.at), ("b1 a1 a2", 1));

            // Nor does Undo bring back what was taken out before the choice.
            session.at = 1;
            session.queue.push(songs[3].clone().into());
            session.clear_rest(cx);
            choose(session, false, cx);
            session.undo(cx);
            assert_eq!(queue(session), "a1 a2");

            // One that was lined up then is heard, and goes after that.
            choose(session, true, cx);
            session.queue = [0, 2, 1].map(|song: usize| songs[song].clone().into()).to_vec();
            (session.at, session.next_up, session.lined_up) = (0, Some(1), Some(None));
            choose(session, false, cx);
            assert_eq!(queue(session), "a1 b1 a2");
            session.next(cx);
            assert_eq!((queue(session).as_str(), session.at), ("a1 b1 a2", 1));
            session.next(cx);
            assert_eq!((queue(session).as_str(), session.at), ("a1 a2", 1));
        });
    }

    #[test]
    fn a_queue_goes_on_with_no_song_of_a_library_just_left_out() {
        with_session("libraries-others", |session, cx| {
            let songs = two_libraries(session, cx);
            session.own.goes_on = true;
            session.queue = [0, 2].map(|song: usize| songs[song].clone().into()).to_vec();
            session.show_library("s", "2", false, cx);
            session.was_read(session.sources[0].clone(), Ok(songs[..2].to_vec()), cx);
            let queued: Vec<&str> = session.queue.iter().map(|song| song.title.as_str()).collect();
            assert_eq!(queued, ["a1", "a2"]);
        });
    }

    #[test]
    fn a_choice_of_libraries_stays_when_the_server_is_out_of_reach() {
        with_session("libraries-offline", |session, cx| {
            two_libraries(session, cx);
            session.show_library("s", "1", false, cx);
            session.was_read(session.sources[0].clone(), Err(anyhow::anyhow!("Could not reach it")), cx);
            assert_eq!((shown(session).len(), &session.sources[0].hidden_libraries), (4, &vec!["1".to_string()]));
            // It still counts with the next answer.
            session.queue = session.library.tracks.iter().cloned().map(Into::into).collect();
            session.was_read(session.sources[0].clone(), Ok(vec![track("b1", "Aru", "Harbour")]), cx);
            assert_eq!((shown(session), session.queue.len()), (vec!["b1"], 2));
            // Without other libraries chosen, songs gone from a server stay in the queue.
            session.was_read(session.sources[0].clone(), Ok(Vec::new()), cx);
            assert_eq!((shown(session).len(), session.queue.len()), (0, 2));
        });
    }

    #[test]
    fn a_choice_of_libraries_is_still_to_be_followed_after_a_restart() {
        with_session("libraries-restart", |session, cx| {
            let songs = two_libraries(session, cx);
            session.queue = songs.iter().cloned().map(Into::into).collect();
            session.show_library("s", "2", false, cx);
            let folder = keep::library(&session.place);
            let written = (0..500).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                shelf_store::load(&folder, "s").is_some_and(|shelf| shelf.read_at == 0)
            });
            assert!(written, "what is kept is noted to be from before");
            // The app is started again before the server has answered.
            session.chosen.clear();
            session.synced.clear();
            session.recall_library(cx);
            assert_eq!(shown(session).len(), 4);
            session.was_read(session.sources[0].clone(), Ok(songs[..2].to_vec()), cx);
            assert_eq!((shown(session), session.queue.len()), (vec!["a1", "a2"], 2));
        });
    }

    #[test]
    fn one_library_of_a_server_stays_on() {
        with_session("libraries-last", |session, cx| {
            two_libraries(session, cx);
            // One that was hidden and is no more on the server does not count.
            session.sources[0].hidden_libraries = vec!["old".into()];
            assert!(!session.is_last_library("s", "1"));
            session.show_library("s", "1", false, cx);
            assert!(session.is_last_library("s", "2") && !session.is_last_library("s", "1"));
            session.show_library("s", "2", false, cx);
            assert_eq!(session.sources[0].hidden_libraries, ["old", "1"]);
            session.show_library("s", "1", true, cx);
            session.show_library("s", "2", false, cx);
            assert_eq!(session.sources[0].hidden_libraries, ["old", "2"]);
        });
    }

    #[test]
    fn songs_of_a_hidden_library_leave_ones_own_queue_while_somebody_else_chooses() {
        with_session("libraries-along", |session, cx| {
            let songs = two_libraries(session, cx);
            along_with_sam(session, cx);
            let own = session.company.kept_mut().expect("it is kept");
            own.queue = songs.iter().cloned().map(Into::into).collect();
            (own.at, own.asked) = (3, 0);
            session.show_library("s", "2", false, cx);
            session.was_read(session.sources[0].clone(), Ok(songs[..2].to_vec()), cx);
            let (own, at) = session.own_queue();
            assert_eq!((own.len(), at, own[at].title.as_str()), (3, 2, "b2"));
            assert_eq!(session.queue.len(), 1, "theirs is as it was");
        });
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

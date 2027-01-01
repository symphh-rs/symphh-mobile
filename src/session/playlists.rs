//! Your own playlists: what they are called, and what is in them. Those a
//! server keeps are only shown.

use std::collections::HashSet;

use gpui_kit::Context;
use symphh_engine::config::{self, Playlist};
use symphh_engine::library::TrackKey;
use symphh_engine::words::plural;

use super::Session;
use super::queue::Taken;

/// How many characters of a name are kept.
const NAME: usize = 200;

/// A playlist that was deleted, and where among the others it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Deleted {
    place: usize,
    playlist: Playlist,
}

/// What the button beside a line of news brings back.
#[derive(Clone, Debug)]
pub enum Undo {
    Playlist(Deleted),
    Songs(Taken),
}

impl Session {
    pub fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.collections.playlists.iter().find(|playlist| playlist.id == id)
    }

    /// Make a playlist with these songs in it.
    pub fn new_playlist(&mut self, name: &str, songs: &[TrackKey], cx: &mut Context<Self>) {
        let Some(name) = tidied(name) else { return };
        let mut playlist = Playlist { id: config::new_id(), name, tracks: Vec::new() };
        let added = add(&mut playlist.tracks, songs);
        // First, so that it gives way to what is said when it goes wrong.
        self.say(said_added(&playlist.name, added, 0), cx);
        self.collections.playlists.push(playlist);
        self.save_collections(cx);
    }

    /// Put those of the songs in a playlist that are not in it yet.
    pub fn add_to_playlist(&mut self, id: &str, songs: &[TrackKey], cx: &mut Context<Self>) {
        let Some(playlist) = self.collections.playlists.iter_mut().find(|playlist| playlist.id == id) else { return };
        let there = playlist.tracks.iter().collect::<HashSet<_>>();
        let there = songs.iter().collect::<HashSet<_>>().intersection(&there).count();
        let added = add(&mut playlist.tracks, songs);
        let said = said_added(&playlist.name, added, there);
        self.say(said, cx);
        if added > 0 {
            self.save_collections(cx);
        }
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

    pub fn rename_playlist(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        if rename(&mut self.collections.playlists, id, name) {
            self.save_collections(cx);
        }
    }

    /// Delete a playlist. What is said then can also bring it back.
    pub fn delete_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(deleted) = delete(&mut self.collections.playlists, id) else { return };
        self.say(format!("“{}” was deleted", deleted.playlist.name), cx);
        if let Some(notice) = &mut self.notice {
            notice.undo = Some(Undo::Playlist(deleted));
        }
        self.save_collections(cx);
    }

    /// Bring back what the line of news says was deleted, or taken out.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(undo) = self.notice.take().and_then(|notice| notice.undo) else { return };
        match undo {
            Undo::Playlist(deleted) => {
                put_back(&mut self.collections.playlists, deleted);
                self.save_collections(cx);
            }
            Undo::Songs(taken) => self.put_back(taken, cx),
        }
        if self.notice.is_none() {
            // What waited behind that line comes now.
            self.dismiss_notice(cx);
        }
    }
}

/// A name as it is kept, or nothing where none is left of it.
fn tidied(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(NAME).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.into())
}

/// False when nothing is different now.
fn rename(playlists: &mut [Playlist], id: &str, name: &str) -> bool {
    let playlist = playlists.iter_mut().find(|playlist| playlist.id == id);
    match playlist.zip(tidied(name)) {
        Some((playlist, name)) if playlist.name != name => {
            playlist.name = name;
            true
        }
        _ => false,
    }
}

fn delete(playlists: &mut Vec<Playlist>, id: &str) -> Option<Deleted> {
    let place = playlists.iter().position(|playlist| playlist.id == id)?;
    Some(Deleted { place, playlist: playlists.remove(place) })
}

fn put_back(playlists: &mut Vec<Playlist>, deleted: Deleted) {
    // A backup read in the meantime may have brought it back already.
    if playlists.iter().all(|playlist| playlist.id != deleted.playlist.id) {
        playlists.insert(deleted.place.min(playlists.len()), deleted.playlist);
    }
}

/// Put the songs at the end, each once and none that is in it already. Says
/// how many that were.
fn add(tracks: &mut Vec<TrackKey>, songs: &[TrackKey]) -> usize {
    let mut held: HashSet<TrackKey> = tracks.iter().cloned().collect();
    let before = tracks.len();
    tracks.extend(songs.iter().filter(|key| held.insert((*key).clone())).cloned());
    tracks.len() - before
}

/// What is said when songs were to go into a playlist, `there` of which were
/// in it before.
fn said_added(name: &str, added: usize, there: usize) -> String {
    match (added, there) {
        (1, 0) => format!("Added to {name}"),
        (_, 0) => format!("Added {} to {name}", plural(added, "song")),
        (0, 1) => format!("It is in {name} already"),
        (0, _) => format!("All {} are in {name} already", plural(there, "song")),
        (_, 1) => format!("Added {} to {name}. The other one was in it already.", plural(added, "song")),
        _ => format!("Added {} to {name}. The other {there} were in it already.", plural(added, "song")),
    }
}

#[cfg(test)]
mod tests {
    use symphh_engine::config::Playlist;
    use symphh_engine::library::{Locator, TrackKey};

    use super::{NAME, add, delete, put_back, rename, said_added, tidied};

    fn songs(ids: &[&str]) -> Vec<TrackKey> {
        ids.iter().map(|id| TrackKey { source_id: "s".into(), locator: Locator::Subsonic((*id).into()) }).collect()
    }

    fn three() -> Vec<Playlist> {
        let list = |id: &str, name: &str, ids: &[&str]| Playlist { id: id.into(), name: name.into(), tracks: songs(ids) };
        vec![list("1", "Night", &["a", "b"]), list("2", "Night", &["c"]), list("3", "Empty", &[])]
    }

    #[test]
    fn a_name_is_trimmed_and_not_endless() {
        assert_eq!(tidied("  Night drive \n").as_deref(), Some("Night drive"));
        assert_eq!([tidied(""), tidied("   ")], [None, None]);
        assert_eq!(tidied(&"夜".repeat(300)).unwrap(), "夜".repeat(NAME));
        assert_eq!(tidied(&format!("{} b", "a".repeat(NAME - 1))).unwrap(), "a".repeat(NAME - 1), "cut at a space");
    }

    #[test]
    fn a_new_name_changes_nothing_else() {
        let mut lists = three();
        assert!(rename(&mut lists, "2", " Empty "), "two may have the same name");
        let mut wanted = three();
        wanted[1].name = "Empty".into();
        assert_eq!(lists, wanted);

        assert!(!rename(&mut lists, "2", "Empty"), "it is that already");
        assert!(!rename(&mut lists, "2", "  "));
        assert!(!rename(&mut lists, "9", "Gone"));
        assert_eq!(lists, wanted);
    }

    #[test]
    fn a_deleted_playlist_comes_back_where_it_was() {
        for id in ["1", "2", "3"] {
            let mut lists = three();
            let deleted = delete(&mut lists, id).expect("it is there");
            assert!(lists.len() == 2 && lists.iter().all(|list| list.id != id));
            put_back(&mut lists, deleted);
            assert_eq!(lists, three());
        }
        assert_eq!(delete(&mut three(), "9"), None);
    }

    #[test]
    fn a_deleted_playlist_comes_back_once_and_fits_what_is_left() {
        let mut lists = three();
        let last = delete(&mut lists, "3").unwrap();
        delete(&mut lists, "1");
        put_back(&mut lists, last.clone());
        put_back(&mut lists, last);
        assert_eq!(lists, three()[1..]);
    }

    #[test]
    fn of_an_album_only_what_is_missing_goes_in() {
        let mut tracks = songs(&["x", "b", "d"]);
        assert_eq!(add(&mut tracks, &songs(&["a", "b", "c", "d", "a"])), 2);
        assert_eq!(tracks, songs(&["x", "b", "d", "a", "c"]), "what was in it stays in its order");
        assert_eq!(add(&mut tracks, &songs(&["a", "b"])), 0);
    }

    #[test]
    fn it_is_said_how_many_went_in() {
        let said = |added, there| said_added("Mix", added, there);
        assert_eq!(said(1, 0), "Added to Mix");
        assert_eq!(said(12, 0), "Added 12 songs to Mix");
        assert_eq!(said(0, 1), "It is in Mix already");
        assert_eq!(said(0, 12), "All 12 songs are in Mix already");
        assert_eq!(said(1, 1), "Added 1 song to Mix. The other one was in it already.");
        assert_eq!(said(5, 7), "Added 5 songs to Mix. The other 7 were in it already.");
    }
}

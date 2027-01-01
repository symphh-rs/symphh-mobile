//! What comes up from the bottom. The shell draws the panel; this fills it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{SourceConfig, SourceKind};
use symphh_engine::dictionary::Dictionary;
use symphh_engine::library::{Library, Track, TrackKey};

use super::add_server::Field;
use super::sources::{self, songs};
use super::{Hub, Orders, Page, Sheet, settings};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::scrollbar::{self, Scrolls};
use crate::look::typing;
use crate::session::{About, Session};

pub struct SheetView {
    hub: Hub,
    sheet: Sheet,
    /// Something was done and the sheet is on its way out. A second tap in
    /// that moment would do it twice.
    done: bool,
    /// Remove or Delete was tapped, and is asked about once more.
    sure: bool,
    /// The last library of a server was to be switched off, and it is asked
    /// whether the whole server is meant.
    last: bool,
    /// The dictionary with the tick.
    picked: Dictionary,
    /// Your playlists, for a sheet that shows them.
    lists: Vec<Listed>,
    lists_scroll: ScrollHandle,
    /// The covers at the top of a sheet for several songs.
    covers: Vec<PathBuf>,
    /// The name of a new playlist, once one is to be made, or what else there
    /// is to type.
    name: Option<(Entity<InputState>, Subscription)>,
    /// What was typed there will not do.
    wrong: bool,
}

/// A playlist as the sheet shows it.
struct Listed {
    id: String,
    name: SharedString,
    count: usize,
    covers: Vec<PathBuf>,
    /// The song is in it, or all of the several.
    holds: bool,
}

impl SheetView {
    pub fn new(hub: Hub, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = hub.session.read(cx);
        let covers = match &sheet {
            Sheet::Songs { songs, .. } => first_covers(&session.library, songs),
            _ => Vec::new(),
        };
        let picked = session.settings.japanese_dictionary.unwrap_or(Dictionary::Ipadic);
        let mut this = Self { hub, sheet, done: false, sure: false, last: false, picked, lists: Vec::new(), lists_scroll: ScrollHandle::new(), covers, name: None, wrong: false };
        this.list_playlists(cx);
        if let Sheet::Source(id) = &this.sheet {
            // Each time, as they can change.
            this.hub.session.update(cx, |session, cx| session.fetch_libraries(id, cx));
        }
        if matches!(this.sheet, Sheet::Name { .. } | Sheet::Number { .. }) {
            this.ask_name(window, cx);
        }
        this
    }

    fn list_playlists(&mut self, cx: &App) {
        let Sheet::AddTo { songs, .. } = &self.sheet else { return };
        let session = self.hub.session.read(cx);
        let listed = session.collections.playlists.iter().map(|playlist| {
            let held: HashSet<&TrackKey> = playlist.tracks.iter().collect();
            Listed {
                id: playlist.id.clone(),
                name: playlist.name.clone().into(),
                count: playlist.tracks.len(),
                covers: first_covers(&session.library, &playlist.tracks),
                holds: songs.iter().all(|key| held.contains(key)),
            }
        });
        self.lists = listed.collect();
    }

    /// Put the sheet away. False when it is going already.
    fn finish(&mut self, cx: &mut Context<Self>) -> bool {
        if std::mem::replace(&mut self.done, true) {
            return false;
        }
        self.hub.close_sheet(cx);
        true
    }

    /// Put the sheet away and do something with the session.
    fn act(&mut self, cx: &mut Context<Self>, does: impl FnOnce(&mut Session, &mut Context<Session>)) {
        if self.finish(cx) {
            self.hub.session.update(cx, does);
        }
    }

    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.finish(cx) {
            self.hub.open(page, window, cx);
        }
    }

    /// Have another sheet take this one's place.
    fn go_on(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.done, true) {
            self.hub.sheet(sheet, window, cx);
        }
    }

    /// The row that leads to your playlists, to put these songs in one.
    fn add_to(&self, what: SharedString, songs: Rc<Vec<TrackKey>>, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        action("add-to", Lucide::ListPlus, "Add to playlist", p).on_click(cx.listener(move |this, _, window, cx| {
            this.go_on(Sheet::AddTo { what: what.clone(), songs: songs.clone() }, window, cx)
        }))
    }

    /// Asks whether it is really to be done.
    fn draw_sure(
        &self,
        question: impl Into<SharedString>,
        text: impl Into<SharedString>,
        does: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
        on_sure: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Div {
        v_flex()
            .px(SIDE)
            .pt(px(8.))
            .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).line_height(relative(1.35)).child(question.into()))
            .child(parts::quiet(text, p).mt(px(2.)).line_height(relative(1.5)))
            .child(
                h_flex()
                    .mt(px(16.))
                    .gap(px(10.))
                    .child(parts::pill("keep", None, "Keep it", false, p).on_click(cx.listener(|this, _, _, cx| {
                        this.finish(cx);
                    })))
                    .child(
                        parts::pill("sure", None, does, true, p)
                            .bg(p.error)
                            .text_color(p.surface)
                            .on_click(cx.listener(move |this, _, _, cx| on_sure(this, cx))),
                    ),
            )
    }

    // ---- A song ---------------------------------------------------------

    fn draw_song(&self, track: &Track, queued: Option<usize>, listed: Option<String>, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let (key, library) = (track.key(), &session.library);
        // It may be gone from the library, or from its place in the queue.
        let place = library.by_key.get(&key).copied();
        let queued = queued.filter(|&at| session.queue.get(at).is_some_and(|there| there.key() == key));
        let plays = queued == Some(session.at);
        let liked = session.is_liked(&key);
        let cover = place.and_then(|place| library.cover_of(place)).or(track.cover.as_ref());
        // Albums and artists of songs that only a playlist brought in have no page.
        let shown = place.filter(|&place| place < library.shown_tracks);
        let album = shown.and_then(|place| library.albums.get(*library.album_of.get(place)?));
        let album = album.map(|album| Page::Album { artist: album.artist.clone(), title: album.title.clone() });
        let artist = shown.and_then(|place| artist_of(library, place)).map(Page::Artist);
        let picture = parts::cover(cover, &track.album, px(56.), px(11.));
        // Not once it was taken out: the same tap would put it in again.
        let listed = listed.filter(|id| session.playlist(id).is_some_and(|list| list.tracks.contains(&key)));
        let is_on = session.is_current(track);

        let mut rows: Vec<Stateful<Div>> = Vec::new();
        match queued {
            Some(_) if plays => {}
            Some(at) => rows.push(
                action("play-next", Lucide::ListStart, "Play next", p).on_click(cx.listener(move |this, _, _, cx| {
                    this.act(cx, |session, cx| session.play_queued_next(at, cx));
                })),
            ),
            None => rows.extend(place.map(|place| {
                action("play-next", Lucide::ListStart, "Play next", p).on_click(cx.listener(move |this, _, _, cx| {
                    this.act(cx, |session, cx| session.enqueue(vec![place], true, cx));
                }))
            })),
        }
        match queued {
            Some(_) if plays => {}
            Some(at) => {
                let last = session.queue.len() - 1;
                rows.extend((at < last).then(|| {
                    action("to-end", Lucide::ListEnd, "Move to the end", p).on_click(cx.listener(move |this, _, _, cx| {
                        this.act(cx, |session, cx| session.move_queued(at, session.queue.len() - 1, cx));
                    }))
                }));
                rows.push(
                    action("unqueue", Lucide::X, "Remove from queue", p)
                        .on_click(cx.listener(move |this, _, _, cx| this.act(cx, |session, cx| session.remove_queued(at, cx)))),
                );
            }
            None => rows.extend(place.map(|place| {
                action("queue", Lucide::ListEnd, "Add to queue", p).on_click(cx.listener(move |this, _, _, cx| {
                    this.act(cx, |session, cx| session.enqueue(vec![place], false, cx));
                }))
            })),
        }
        let (heart, like) = if liked { (Lucide::HeartOff, "Unlike") } else { (Lucide::Heart, "Like") };
        let liking = key.clone();
        rows.push(action("like", heart, like, p).on_click(cx.listener(move |this, _, _, cx| {
            let key = liking.clone();
            this.act(cx, |session, cx| session.toggle_like(key, cx));
        })));
        if place.is_some() {
            let what = format!("{} / {}", track.title, track.artist);
            rows.push(self.add_to(what.into(), Rc::new(vec![key.clone()]), p, cx));
        }
        rows.extend(listed.map(|id| {
            action("unlist", Lucide::X, "Remove from playlist", p).on_click(cx.listener(move |this, _, _, cx| {
                this.act(cx, |session, cx| session.toggle_in_playlist(&id, &key, cx));
            }))
        }));
        rows.extend(album.map(|page| {
            action("album", Lucide::Disc3, "Go to album", p)
                .on_click(cx.listener(move |this, _, window, cx| this.open(page.clone(), window, cx)))
        }));
        rows.extend(artist.map(|page| {
            action("artist", Lucide::MicVocal, "Go to artist", p)
                .on_click(cx.listener(move |this, _, window, cx| this.open(page.clone(), window, cx)))
        }));
        // Of the song that is on: how it plays, and when the music is to stop.
        if is_on {
            let row = |id: &'static str, icon: Lucide, label: &'static str, sheet: Sheet| {
                action(id, icon, label, p).on_click(cx.listener(move |this, _, window, cx| this.go_on(sheet.clone(), window, cx)))
            };
            rows.push(row("tune", Lucide::SlidersHorizontal, "Sound and playback", Sheet::Tune));
            rows.push(row("path", Lucide::AudioWaveform, "Sound path", Sheet::Path));
            rows.push(action("sleep", Lucide::Moon, "Sleep timer", p).on_click(cx.listener(|this, _, window, cx| {
                if !std::mem::replace(&mut this.done, true) {
                    settings::away::pick_sleep(&this.hub, window, cx);
                }
            })));
        }
        v_flex().child(head(Some(picture), track.title.clone(), track.artist.clone(), p)).child(rule(p)).children(rows)
    }

    // ---- The queue ------------------------------------------------------

    fn draw_queue(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let rest = session.follow_it();
        let under = if rest == 0 { "Nothing follows".into() } else { format!("{} to come", songs(rest)) };
        let hub = self.hub.session.clone();
        let save = Sheet::Name {
            title: "Save as playlist".into(),
            now: "".into(),
            button: "Save",
            on_done: Rc::new(move |name, _, cx| hub.update(cx, |session, cx| session.save_queue_as(&name, cx))),
        };
        v_flex()
            .child(head(None, "Queue", under, p))
            .child(rule(p))
            .child(
                action("save-queue", Lucide::ListMusic, "Save as playlist", p)
                    .on_click(cx.listener(move |this, _, window, cx| this.go_on(save.clone(), window, cx))),
            )
            .when(rest > 0, |sheet| {
                sheet.child(
                    action("clear-rest", Lucide::ListX, "Clear what follows", p)
                        .on_click(cx.listener(|this, _, _, cx| this.act(cx, |session, cx| session.clear_rest(cx)))),
                )
            })
    }

    // ---- Several songs --------------------------------------------------

    fn draw_songs(
        &self,
        title: SharedString,
        under: SharedString,
        keys: &Rc<Vec<TrackKey>>,
        own: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let picture = collage(&self.covers, &title, px(56.), px(11.));
        let sheet = v_flex().child(head(Some(picture), title.clone(), under.clone(), p)).child(rule(p));
        if let Some(id) = own.clone().filter(|_| self.sure) {
            let count = self.hub.session.read(cx).playlist(&id).map_or(0, |list| list.tracks.len());
            return sheet.child(self.draw_sure(format!("Delete “{title}”?"), what_goes(count), "Delete", p, cx, move |this, cx| {
                if this.finish(cx) {
                    this.hub.session.update(cx, |session, cx| session.delete_playlist(&id, cx));
                    this.hub.forget(&Page::Playlist(id.clone()), cx);
                }
            }));
        }
        let row = |id: &'static str, icon, label, does: fn(&mut Session, Vec<usize>, &mut Context<Session>)| {
            let keys = keys.clone();
            action(id, icon, label, p).on_click(cx.listener(move |this, _, _, cx| {
                this.act(cx, |session, cx| {
                    let places = session.held(&keys);
                    if !places.is_empty() {
                        does(session, places, cx);
                    }
                });
            }))
        };
        let rows = [
            row("play-next", Lucide::ListStart, "Play next", |session, places, cx| session.enqueue(places, true, cx)),
            row("queue", Lucide::ListEnd, "Add to queue", |session, places, cx| session.enqueue(places, false, cx)),
            row("shuffle", Lucide::Shuffle, "Shuffle", |session, places, cx| session.play_mixed(places, cx)),
        ];
        let of = SharedString::from(format!("{title} / {}", songs(keys.len())));
        let add = self.add_to(of, keys.clone(), p, cx);
        sheet
            .when(!keys.is_empty(), |sheet| sheet.children(rows).child(add))
            .when_some(own, |sheet, id| {
                let session = self.hub.session.clone();
                let rename = Sheet::Name {
                    title: "Rename playlist".into(),
                    now: title,
                    button: "Rename",
                    on_done: Rc::new(move |name, _, cx| session.update(cx, |session, cx| session.rename_playlist(&id, &name, cx))),
                };
                sheet
                    .child(action("rename", Lucide::Pencil, "Rename", p).on_click(cx.listener(move |this, _, window, cx| {
                        this.go_on(rename.clone(), window, cx)
                    })))
                    .child(action_in("delete", Lucide::Trash, "Delete", p.error, p.error, p).on_click(cx.listener(|this, _, _, cx| {
                        this.sure = true;
                        cx.notify();
                    })))
            })
    }

    // ---- Into a playlist ------------------------------------------------

    /// Where a name is wanted there is a field from here on.
    fn ask_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            InputState::new(window, cx).autocapitalize(Autocapitalize::Sentences).input_action(TextInputAction::Done)
        });
        let entered = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => this.named(window, cx),
                InputEvent::Change => this.wrong = false,
                _ => {}
            }
        });
        if let Sheet::Name { now, .. } = &self.sheet {
            name.update(cx, |name, cx| name.set_value(now.clone(), window, cx));
        }
        typing::focus(&name, window, cx);
        self.name = Some((name, entered));
        cx.notify();
    }

    /// The name is there: do what it was asked for.
    fn named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = &self.name else { return };
        let name = field.read(cx).value().trim().to_string();
        let number = match &self.sheet {
            Sheet::Number { most, .. } => number_in(&name, *most),
            _ => None,
        };
        self.wrong = matches!(self.sheet, Sheet::Number { .. }) && number.is_none();
        if name.is_empty() || self.wrong {
            typing::focus(field, window, cx);
            cx.notify();
            return;
        }
        window.blur(cx);
        match self.sheet.clone() {
            Sheet::AddTo { songs, .. } => self.act(cx, |session, cx| session.new_playlist(&name, &songs, cx)),
            Sheet::Name { on_done, .. } => {
                if self.finish(cx) {
                    on_done(name, window, cx);
                }
            }
            Sheet::Number { on_done, .. } => {
                if let Some(number) = number.filter(|_| self.finish(cx)) {
                    on_done(number, window, cx);
                }
            }
            _ => {}
        }
    }

    fn draw_new_playlist(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((name, _)) = &self.name else {
            return parts::row("new-playlist", false, p)
                .on_click(cx.listener(|this, _, window, cx| this.ask_name(window, cx)))
                .child(sources::square(Lucide::Plus, p.surface_container_highest, p.on_surface))
                .child(div().text_size(px(14.5)).font_weight(FontWeight::MEDIUM).child("New playlist"))
                .into_any_element();
        };
        self.draw_name(name, "Name", "Create", p, window, cx).into_any_element()
    }

    /// The field for a name, with the button for when it is there.
    fn draw_name(
        &self,
        name: &Entity<InputState>,
        label: &'static str,
        button: &'static str,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let this = cx.weak_entity();
        let field = Field {
            label,
            state: name,
            content: None,
            dots: false,
            wrong: self.wrong,
            still: false,
            right: None,
            on_return: Rc::new(move |window, cx| {
                this.update(cx, |this, cx| this.named(window, cx)).ok();
            }),
        };
        h_flex()
            .px(SIDE)
            .py(px(2.))
            .gap(px(10.))
            .child(div().flex_1().min_w_0().child(field.draw(p, window, cx)))
            .child(
                parts::pill("named", None, button, true, p)
                    .flex_none()
                    .px(px(20.))
                    .on_click(cx.listener(|this, _, window, cx| this.named(window, cx))),
            )
    }

    /// One song goes in and out of each with a tap. Several go into one, and
    /// what came of it is said then.
    fn draw_add_to(&self, what: SharedString, keys: &Rc<Vec<TrackKey>>, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let several = keys.len() > 1;
        let rows = self.lists.iter().enumerate().map(|(n, list)| {
            let (keys, id) = (keys.clone(), list.id.clone());
            parts::row(("playlist", n), false, p)
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| match keys.as_slice() {
                    [key] => {
                        this.hub.session.update(cx, |session, cx| session.toggle_in_playlist(&id, key, cx));
                        this.list_playlists(cx);
                        cx.notify();
                    }
                    several => this.act(cx, |session, cx| session.add_to_playlist(&id, several, cx)),
                }))
                .child(collage(&list.covers, &list.name, px(46.), px(9.)))
                .child(parts::two_lines(list.name.clone(), songs(list.count), p.on_surface, p))
                .when(!several || list.holds, |row| row.child(tick(list.holds, p).mr(px(2.))))
        });
        let rows: Vec<_> = rows.collect();
        let typing = self.name.is_some();
        // What is above and below the playlists stays while they scroll. The
        // shell gives a sheet 86% of the screen, with the keyboard in it.
        let below = parts::insets(window).bottom.max(parts::keyboard(window)).max(px(12.));
        let taken = px(22. + 64. + 60. + if typing { 14. } else { 66. });
        let room = (window.viewport_size().height * 0.86 - below - taken).max(px(60.));
        v_flex()
            .child(
                v_flex()
                    .px(SIDE)
                    .pb(px(10.))
                    .child(parts::headline("Add to playlist", 23.))
                    .child(parts::quiet(what, p).mt(px(2.)).truncate()),
            )
            .child(self.draw_new_playlist(p, window, cx))
            .child(self.draw_scrolled(room, rows))
            .when(!typing, |sheet| {
                let done = if several { "Cancel" } else { "Done" };
                sheet.child(
                    h_flex().px(SIDE).pt(px(14.)).child(parts::pill("done", None, done, !several, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.finish(cx);
                        },
                    ))),
                )
            })
    }

    /// The playlists, which scroll in their own room. While there are more of
    /// them above, a finger going down scrolls them and does not pull the sheet.
    fn draw_scrolled(&self, room: Pixels, rows: Vec<Stateful<Div>>) -> Stateful<Div> {
        let scroll = self.lists_scroll.clone();
        div()
            .id("playlists-room")
            .relative()
            .on_scroll(move |event, _, cx| {
                if event.touch_phase == TouchPhase::Started && scroll.offset().y < px(-1.) {
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .id("playlists")
                    .max_h(room)
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.lists_scroll)
                    .children(rows),
            )
            .child(scrollbar::bar(Scrolls::Page(self.lists_scroll.clone()), px(0.)).beside())
    }

    // ---- A source -------------------------------------------------------

    fn draw_source(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let Some(source) = session.source(id).cloned() else { return v_flex() };
        let on_phone = matches!(source.kind, SourceKind::Local { .. });
        let whose = match &source.kind {
            SourceKind::Local { .. } if cfg!(target_os = "ios") => "The sympHH folder in the Files app".to_string(),
            SourceKind::Local { path } => path.display().to_string(),
            SourceKind::Subsonic { url, username } | SourceKind::Jellyfin { url, username, .. } => format!("{username} / {url}"),
        };
        let failed = sources::why_failed(session, id);
        let known = session.songs_of(id).filter(|&count| count > 0);
        let sheet = v_flex().child(head(Some(sources::picture(&source, p).into_any_element()), sources::kind_of(&source), whose, p));

        if self.sure {
            let text = if on_phone {
                "Its songs leave the app. The files stay on the phone."
            } else {
                "Its songs leave the app. Nothing changes on the server."
            };
            let id = id.to_string();
            return sheet.child(rule(p)).child(self.draw_sure("Remove this source?", text, "Remove", p, cx, move |this, cx| {
                this.act(cx, |session, cx| session.remove_source(&id, cx));
            }));
        }

        if self.last {
            let text = "At least one library stays on. Switched off, the server keeps its place here and none of its songs show.";
            let id = id.to_string();
            return sheet.child(rule(p)).child(self.draw_sure("Switch off the whole server?", text, "Switch off", p, cx, move |this, cx| {
                this.act(cx, |session, cx| session.enable_source(&id, false, cx));
            }));
        }

        let again = source.clone();
        let libraries = (source.enabled && source.has_libraries()).then(|| self.draw_libraries(&source, p, cx));
        sheet
            .children(failed.map(|why| {
                let known = known.map(|count| format!(" The {} known from before are shown.", songs(count))).unwrap_or_default();
                v_flex()
                    .px(SIDE)
                    .pt(px(6.))
                    .gap(px(4.))
                    .text_size(px(13.))
                    .line_height(relative(1.45))
                    .child(div().text_color(p.error).child(why))
                    .child(parts::quiet(format!("It could not be read the last time.{known}"), p))
            }))
            .child(rule(p))
            // One that is off is read when it is switched on.
            .when(source.enabled, |sheet| {
                sheet.child(action("again", Lucide::RefreshCw, "Read again", p).on_click(cx.listener(move |this, _, _, cx| {
                    let source = again.clone();
                    this.act(cx, |session, cx| session.sync(source, cx));
                })))
            })
            .child(action_in("remove", Lucide::Trash, "Remove", p.error, p.error, p).on_click(cx.listener(|this, _, _, cx| {
                this.sure = true;
                cx.notify();
            })))
            .children(libraries)
    }

    /// Which of a server's libraries are shown, with a switch for each.
    fn draw_libraries(&self, source: &SourceConfig, p: Palette, cx: &mut Context<Self>) -> Div {
        let quiet = |text: String| parts::quiet(text, p).px(SIDE).line_height(relative(1.45));
        let session = self.hub.session.read(cx);
        // What was switched shows once the server has answered.
        let reads = session.is_syncing(&source.id).then(|| parts::quiet("reading…", p));
        let heading = div().flex_1().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child("Libraries");
        let list = v_flex().child(rule(p)).child(h_flex().px(SIDE).pt(px(6.)).pb(px(2.)).child(heading).children(reads));
        let libraries = match session.libraries.get(&source.id) {
            None => return list.child(quiet("Loading…".into())),
            Some(Err(why)) => {
                let id = source.id.clone();
                return list.child(quiet(why.clone()).text_color(p.error)).child(
                    action("libraries-again", Lucide::RefreshCw, "Try again", p).on_click(cx.listener(move |this, _, _, cx| {
                        this.hub.session.update(cx, |session, cx| session.fetch_libraries(&id, cx));
                    })),
                );
            }
            Some(Ok(libraries)) => libraries.clone(),
        };
        match libraries.as_slice() {
            [] => return list.child(quiet("This server does not list any.".into())),
            // With nothing to choose from there is nothing to switch.
            [one] if !source.hidden_libraries.contains(&one.id) => {
                return list.child(quiet(format!("This server has one, “{}”.", one.name)));
            }
            _ => {}
        }
        let rows = libraries.into_iter().enumerate().map(|(n, library)| {
            let on = !source.hidden_libraries.contains(&library.id);
            let id = source.id.clone();
            h_flex()
                .id(("library", n))
                .min_h(px(46.))
                .px(SIDE)
                .gap_3()
                .text_size(px(15.))
                .active(move |row| row.bg(p.pressed()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let session = this.hub.session.clone();
                    if on && session.read(cx).is_last_library(&id, &library.id) {
                        this.last = true;
                        cx.notify();
                    } else {
                        session.update(cx, |session, cx| session.show_library(&id, &library.id, !on, cx));
                    }
                }))
                .child(div().flex_1().min_w_0().truncate().child(library.name.clone()))
                .child(parts::toggle(on, p))
        });
        let rows: Vec<_> = rows.collect();
        list.child(
            quiet("The songs of one that is off stay out of your library, search and shuffle. The server's playlists still play them.".into())
                .pb(px(4.)),
        )
        .children(rows)
    }

    // ---- A dictionary ---------------------------------------------------

    /// Asked on the first start, and opened from the settings later on.
    fn draw_dictionary(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let first = !session.settings.dictionary_asked;
        let picked = self.picked;
        let choices = Dictionary::ALL.map(|dictionary| {
            let on = dictionary == picked;
            let held = held(session, dictionary);
            let part = if let Held::Coming(part) = held { Some(part) } else { None };
            let failed = matches!(held, Held::Failed(_));
            let small = |text: SharedString| div().text_size(px(12.5)).text_color(p.on_surface_variant).child(text);
            h_flex()
                .id(called(dictionary))
                .mt(px(8.))
                .pl(px(16.))
                .pr(px(14.))
                .py(px(12.))
                .gap(px(14.))
                .rounded(px(18.))
                .bg(if on { p.secondary_container } else { p.surface_container_high })
                .active(|row| row.opacity(0.8))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picked = dictionary;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(called(dictionary)))
                        .child(small(about(dictionary).into()))
                        .child(small(costs(dictionary, &held).into()).when(failed, |line| line.text_color(p.error).line_clamp(3)))
                        .children(part.map(|part| progress(part, p).mt(px(6.)))),
                )
                .child(tick(on, p))
        });
        let [left, right] = answers(&held(session, picked), session.settings.japanese_dictionary == Some(picked), first);
        let button = |id: &'static str, (label, does): (&'static str, Answer), filled: bool| {
            let icon = (does == Answer::Get).then_some(Lucide::Download).filter(|_| label != "Use it");
            parts::pill(id, icon, label, filled, p).on_click(cx.listener(move |this, _, _, cx| {
                this.act(cx, |session, cx| match does {
                    Answer::Get => session.get_dictionary(picked, cx),
                    Answer::Remove => session.remove_dictionary(picked, cx),
                    Answer::Decline => session.decline_dictionary(cx),
                    Answer::Nothing => {}
                });
            }))
        };
        v_flex()
            .px(SIDE)
            .child(parts::headline("Japanese lyrics", 23.))
            .child(
                parts::quiet(
                    "A dictionary puts furigana over kanji and a reading in Latin letters under each line. \
                     It also lets you find kanji names by typing them in Latin letters.",
                    p,
                )
                .mt(px(4.))
                .line_height(relative(1.5)),
            )
            .child(sample(p).mt(px(14.)).mb(px(4.)))
            .children(choices)
            .child(h_flex().mt(px(16.)).gap(px(10.)).child(button("left", left, false)).child(button("right", right, true)))
            .when(first, |sheet| {
                sheet.child(parts::quiet("You can change this later in Settings.", p).text_size(px(12.5)).text_center().mt(px(10.)))
            })
    }

    // ---- One of a few ---------------------------------------------------

    fn draw_pick(
        &self,
        title: SharedString,
        options: &[SharedString],
        chosen: usize,
        on_pick: Rc<dyn Fn(usize, &mut Window, &mut App)>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = options.iter().enumerate().map(|(n, option)| {
            let on_pick = on_pick.clone();
            option_row(n, option.clone(), n == chosen, p).on_click(cx.listener(move |this, _, window, cx| {
                // Away first: what is picked may bring up another sheet.
                if this.finish(cx) {
                    on_pick(n, window, cx);
                }
            }))
        });
        let rows: Vec<_> = rows.collect();
        v_flex().child(parts::headline(title, 23.).px(SIDE).pb(px(8.))).children(rows)
    }

    /// The directions of the order there is, and under them all orders.
    fn draw_order(&self, Orders { names, chosen, ways, back, on_pick }: Orders, p: Palette, cx: &mut Context<Self>) -> Div {
        let (this, turn) = (cx.weak_entity(), on_pick.clone());
        let ways = parts::switcher("ways", &ways, Some(usize::from(back)), p, move |way, window, cx| {
            let gone = this.update(cx, |this, cx| this.finish(cx));
            if gone.is_ok_and(|gone| gone) {
                turn(chosen, way == 1, window, cx);
            }
        });
        let rows = names.iter().enumerate().map(|(n, name)| {
            let on_pick = on_pick.clone();
            option_row(n, *name, n == chosen, p).on_click(cx.listener(move |this, _, window, cx| {
                if this.finish(cx) {
                    // Another one begins the way it is mostly wanted.
                    on_pick(n, back && n == chosen, window, cx);
                }
            }))
        });
        let rows: Vec<_> = rows.collect();
        v_flex()
            .child(parts::headline("Order", 23.).px(SIDE))
            .child(div().px(SIDE).pt(px(12.)).pb(px(8.)).child(ways))
            .children(rows)
    }
}

impl Render for SheetView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        match self.sheet.clone() {
            Sheet::Song { track, queued, listed } => self.draw_song(&track, queued, listed, p, cx),
            Sheet::Queue => self.draw_queue(p, cx),
            Sheet::AddTo { what, songs } => self.draw_add_to(what, &songs, p, window, cx),
            Sheet::Songs { title, under, songs, own } => self.draw_songs(title, under, &songs, own, p, cx),
            Sheet::About { name, about } => draw_about(name, about, p),
            Sheet::Source(id) => self.draw_source(&id, p, cx),
            Sheet::Dictionary => self.draw_dictionary(p, cx),
            // These have views of their own.
            Sheet::Visual | Sheet::Timing | Sheet::Path | Sheet::Tune | Sheet::People => v_flex(),
            Sheet::Name { title, button, .. } => {
                let field = self.name.as_ref().map(|(name, _)| self.draw_name(name, "Name", button, p, window, cx));
                v_flex().child(parts::headline(title, 23.).px(SIDE).pb(px(8.))).children(field)
            }
            Sheet::Number { title, label, .. } => {
                let field = self.name.as_ref().map(|(number, _)| self.draw_name(number, label, "Set", p, window, cx));
                v_flex().child(parts::headline(title, 23.).px(SIDE).pb(px(8.))).children(field)
            }
            Sheet::Order(orders) => self.draw_order(orders, p, cx),
            Sheet::Pick { title, options, chosen, on_pick } => self.draw_pick(title, &options, chosen, on_pick, p, cx),
        }
    }
}

/// What a playlist takes with it when it is deleted.
fn what_goes(count: usize) -> String {
    match count {
        0 => "There is nothing in it.".into(),
        1 => "It has 1 song, and the song itself stays.".into(),
        _ => format!("It has {}, and the songs themselves stay.", songs(count)),
    }
}

/// The whole number that was typed, where it is one from 1 up to `most`.
fn number_in(text: &str, most: u32) -> Option<u32> {
    text.trim().parse().ok().filter(|number| (1..=most).contains(number))
}

/// An artist's biography. The panel scrolls by itself.
fn draw_about(name: SharedString, about: About, p: Palette) -> Div {
    v_flex()
        .px(SIDE)
        .child(parts::headline(name, 23.))
        .child(parts::quiet(format!("From {}", about.from), p).mt(px(2.)))
        .child(div().pt(px(14.)).pb(px(8.)).text_size(px(15.)).line_height(relative(1.55)).child(about.text))
}

// ---- Parts ----------------------------------------------------------------

/// What the sheet is about, at its top.
fn head(picture: Option<AnyElement>, title: impl Into<SharedString>, under: impl Into<SharedString>, p: Palette) -> Div {
    h_flex().px(SIDE).py(px(7.)).gap_3().children(picture).child(
        v_flex()
            .flex_1()
            .min_w_0()
            .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).line_height(relative(1.3)).line_clamp(2).text_ellipsis().child(title.into()))
            .child(div().truncate().text_size(px(12.5)).text_color(p.on_surface_variant).child(under.into())),
    )
}

fn rule(p: Palette) -> Div {
    div().h(px(1.)).flex_none().mx(SIDE).mt(px(8.)).mb(px(6.)).bg(p.outline_variant.opacity(0.7))
}

/// One thing to do.
fn action(id: &'static str, icon: Lucide, label: &'static str, p: Palette) -> Stateful<Div> {
    action_in(id, icon, label, p.on_surface_variant, p.on_surface, p)
}

fn action_in(id: &'static str, icon: Lucide, label: &'static str, icon_colour: Hsla, colour: Hsla, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .flex_none()
        .h(px(50.))
        .px(px(24.))
        .gap(px(20.))
        .text_size(px(15.))
        .text_color(colour)
        .active(move |row| row.bg(p.pressed()))
        .child(parts::icon(icon, 22., icon_colour))
        .child(label)
}

/// One of a few to pick from.
fn option_row(n: usize, name: impl Into<SharedString>, on: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(("option", n))
        .h(px(50.))
        .px(px(24.))
        .gap(px(14.))
        .text_size(px(15.))
        .active(move |row| row.bg(p.pressed()))
        .child(div().flex_1().min_w_0().truncate().child(name.into()))
        .when(on, |row| row.child(tick(true, p)))
}

fn tick(on: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .size(px(24.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .map(|round| match on {
            true => round.bg(p.primary).child(parts::icon(Lucide::Check, 15., p.on_primary)),
            false => round.border_2().border_color(p.outline),
        })
}

/// How far something has got, 0.0 to 1.0.
pub(super) fn progress(part: f32, p: Palette) -> Div {
    div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(p.outline_variant)
        .child(div().h_full().w(relative(part.clamp(0., 1.))).rounded_full().bg(p.primary))
}

/// One cover, or four as one picture where there are as many.
fn collage(covers: &[PathBuf], seed: &str, size: Pixels, radius: Pixels) -> AnyElement {
    let [a, b, c, d] = covers else { return parts::cover(covers.first(), seed, size, radius) };
    let half = size / 2.;
    let quarter = |path: &PathBuf| img(path.clone()).size(half).object_fit(ObjectFit::Cover);
    div()
        .flex_none()
        .size(size)
        .rounded(radius)
        .flex()
        .flex_wrap()
        .child(quarter(a).rounded_tl(radius))
        .child(quarter(b).rounded_tr(radius))
        .child(quarter(c).rounded_bl(radius))
        .child(quarter(d).rounded_br(radius))
        .into_any_element()
}

/// The covers of the first four albums among these songs, or only the first
/// cover where there are fewer.
fn first_covers(library: &Library, songs: &[TrackKey]) -> Vec<PathBuf> {
    let mut covers: Vec<PathBuf> = Vec::new();
    for key in songs {
        let cover = library.by_key.get(key).and_then(|&place| library.cover_of(place));
        if let Some(cover) = cover.filter(|cover| !covers.contains(cover)) {
            covers.push(cover.clone());
            if covers.len() == 4 {
                return covers;
            }
        }
    }
    covers.truncate(1);
    covers
}

/// The artist whose page a song belongs to: its own if there is one, and
/// otherwise its album's.
fn artist_of(library: &Library, place: usize) -> Option<String> {
    let track = library.tracks.get(place)?;
    let named = |name: &str| {
        let name = name.to_lowercase();
        library.artists.iter().find(|artist| artist.name.to_lowercase() == name).map(|artist| artist.name.clone())
    };
    named(&track.artist).or_else(|| named(&track.album_artist))
}

// ---- Dictionaries -----------------------------------------------------------

/// How much of a dictionary is on the phone.
pub(super) enum Held {
    No,
    Coming(f32),
    Failed(String),
    Here,
}

pub(super) fn held(session: &Session, dictionary: Dictionary) -> Held {
    match session.dictionaries.get(&dictionary) {
        Some(download) if download.running => Held::Coming(download.part(dictionary)),
        Some(download) => Held::Failed(download.failed.clone().unwrap_or_default()),
        // One that is wanted and not here is fetched as the app starts.
        None if session.settings.dictionaries_wanted.contains(&dictionary) => Held::Here,
        None => Held::No,
    }
}

pub(super) fn called(dictionary: Dictionary) -> &'static str {
    match dictionary {
        Dictionary::Ipadic => "IPADIC",
        Dictionary::Sudachi => "Sudachi",
    }
}

fn about(dictionary: Dictionary) -> &'static str {
    match dictionary {
        Dictionary::Ipadic => "Small and quick to get",
        Dictionary::Sudachi => "Large, more exact, knows rarer words",
    }
}

fn costs(dictionary: Dictionary, held: &Held) -> String {
    let pin = dictionary.pin();
    match held {
        Held::No => format!("{} MB download, {} MB on the phone", pin.bytes / 1_000_000, pin.on_disk_mb),
        Held::Coming(part) => format!("Getting it, {:.0}%", part * 100.),
        Held::Failed(why) => format!("Could not be fetched: {why}"),
        Held::Here => format!("On the phone, {} MB", pin.on_disk_mb),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Get,
    Remove,
    /// Not on the first start, and do not ask again.
    Decline,
    Nothing,
}

/// The two buttons under the dictionaries, for the one with the tick.
fn answers(held: &Held, in_use: bool, first: bool) -> [(&'static str, Answer); 2] {
    let used = if in_use { ("Done", Answer::Nothing) } else { ("Use it", Answer::Get) };
    match held {
        _ if first => [("Not now", Answer::Decline), ("Get it", Answer::Get)],
        Held::No => [("Cancel", Answer::Nothing), ("Get it", Answer::Get)],
        Held::Coming(_) => [("Stop", Answer::Remove), used],
        Held::Failed(_) => [("Remove", Answer::Remove), ("Try again", Answer::Get)],
        Held::Here => [("Remove", Answer::Remove), used],
    }
}

/// A line as it looks with a dictionary: "your voice echoes from afar".
fn sample(p: Palette) -> Div {
    const LINE: [(&str, &str); 8] =
        [("君", "きみ"), ("の", ""), ("声", "こえ"), ("が", ""), ("遠", "とお"), ("くで", ""), ("響", "ひび"), ("く", "")];
    let pieces = LINE.map(|(text, reading)| {
        v_flex()
            .items_center()
            .child(div().h(px(14.)).text_size(px(10.5)).line_height(px(14.)).child(reading))
            .child(div().text_size(px(23.)).line_height(px(30.)).font_weight(FontWeight::MEDIUM).child(text))
    });
    v_flex()
        .items_center()
        .rounded(px(18.))
        .px(px(10.))
        .pt(px(8.))
        .pb(px(12.))
        .bg(p.surface)
        .text_color(p.primary)
        .child(h_flex().items_end().children(pieces))
        .child(div().text_size(px(13.5)).child("kimi no koe ga tooku de hibiku"))
}

#[cfg(test)]
mod tests {
    // By name: all of GPUI would bring its own `test` along.
    use super::{Held, answers, number_in};

    #[test]
    fn only_a_whole_number_in_the_range_will_do() {
        assert_eq!(["1", " 50 ", "007"].map(|text| number_in(text, 50)), [Some(1), Some(50), Some(7)]);
        assert!(["", "0", "51", "-3", "2.5", "two", "99999999999"].iter().all(|text| number_in(text, 50).is_none()));
    }

    #[test]
    fn the_buttons_fit_the_dictionary_with_the_tick() {
        let labels = |held: Held, in_use, first| answers(&held, in_use, first).map(|(label, _)| label);
        assert_eq!(labels(Held::No, false, true), ["Not now", "Get it"]);
        assert_eq!(labels(Held::No, false, false), ["Cancel", "Get it"]);
        assert_eq!(labels(Held::Coming(0.5), true, false), ["Stop", "Done"]);
        assert_eq!(labels(Held::Here, false, false), ["Remove", "Use it"]);
        assert_eq!(labels(Held::Failed(String::new()), true, false), ["Remove", "Try again"]);
    }
}

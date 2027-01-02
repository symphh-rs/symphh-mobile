//! What comes up from the bottom. The shell draws the panel; this fills it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{Playlist, SourceKind};
use symphh_engine::dictionary::Dictionary;
use symphh_engine::library::{Library, Track, TrackKey};

use super::add_server::Field;
use super::sources::{self, songs};
use super::{Hub, Page, Sheet, settings};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::look::scrollbar::{self, Scrolls};
use crate::look::typing;
use crate::session::{Lost, Session};

pub struct SheetView {
    hub: Hub,
    sheet: Sheet,
    /// Something was done and the sheet is on its way out. A second tap in
    /// that moment would do it twice.
    done: bool,
    /// Remove was tapped, and is asked about once more.
    sure: bool,
    /// The dictionary with the tick.
    picked: Dictionary,
    /// Your playlists, for a sheet that shows them.
    lists: Vec<Listed>,
    lists_scroll: ScrollHandle,
    /// The covers at the top of a sheet for several songs.
    covers: Vec<PathBuf>,
    /// The name of a new playlist, once one is to be made.
    name: Option<(Entity<InputState>, Subscription)>,
}

/// A playlist as the sheet shows it.
struct Listed {
    id: String,
    name: SharedString,
    count: usize,
    covers: Vec<PathBuf>,
    /// The song is in it.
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
        let mut this = Self { hub, sheet, done: false, sure: false, picked, lists: Vec::new(), lists_scroll: ScrollHandle::new(), covers, name: None };
        this.list_playlists(cx);
        if matches!(this.sheet, Sheet::Name { .. }) {
            this.ask_name(window, cx);
        }
        this
    }

    fn list_playlists(&mut self, cx: &App) {
        let Sheet::AddTo(track) = &self.sheet else { return };
        let (key, session) = (track.key(), self.hub.session.read(cx));
        // One stays while the sheet is open, or a song that was taken out of it
        // by mistake could not be put back.
        let stays = |playlist: &Playlist| self.lists.iter().any(|list| list.id == playlist.id);
        let fits = |playlist: &&Playlist| session.offers(playlist, &key.source_id) || stays(playlist);
        // Of one source at a time, only its songs count.
        let counts = |song: &&TrackKey| !session.can_switch() || song.source_id == key.source_id;
        let listed = session.collections.playlists.iter().filter(fits).map(|playlist| Listed {
            id: playlist.id.clone(),
            name: playlist.name.clone().into(),
            count: playlist.tracks.iter().filter(counts).count(),
            covers: first_covers(&session.library, &playlist.tracks),
            holds: playlist.tracks.contains(&key),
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

    /// Put songs in the queue. The sheet goes, or a question takes its place.
    fn enqueue(&mut self, places: Vec<usize>, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.finish(cx) {
            self.hub.enqueue(places, next, window, cx);
        }
    }

    // ---- A song ---------------------------------------------------------

    fn draw_song(&self, track: &Track, queued: Option<usize>, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let (key, library) = (track.key(), &session.library);
        // It may be gone from the library, or from its place in the queue.
        let place = library.by_key.get(&key).copied();
        let queued = queued.filter(|&at| session.queue.get(at).is_some_and(|there| there.key() == key));
        let plays = queued == Some(session.at);
        let (liked, there) = (session.is_liked(&key), session.has_song(&key));
        let cover = place.and_then(|place| library.cover_of(place)).or(track.cover.as_ref());
        let shown = place.filter(|_| session.is_listed(&key));
        let album = shown.and_then(|place| library.albums.get(*library.album_of.get(place)?));
        let album = album.map(|album| Page::Album { artist: album.artist.clone(), title: album.title.clone() });
        let artist = shown.and_then(|place| artist_of(library, place)).map(Page::Artist);
        let picture = parts::cover(cover, &track.album, px(56.), px(11.));

        let mut rows: Vec<Stateful<Div>> = Vec::new();
        match queued {
            Some(_) if plays => {}
            Some(at) => rows.push(
                action("play-next", Lucide::ListStart, "Play next", p).on_click(cx.listener(move |this, _, _, cx| {
                    this.act(cx, |session, cx| session.move_queued(at, next_place(at, session.at), cx));
                })),
            ),
            None => rows.extend(place.map(|place| {
                action("play-next", Lucide::ListStart, "Play next", p).on_click(cx.listener(move |this, _, window, cx| {
                    this.enqueue(vec![place], true, window, cx);
                }))
            })),
        }
        match queued {
            Some(_) if plays => {}
            Some(at) => rows.push(
                action("unqueue", Lucide::X, "Remove from queue", p)
                    .on_click(cx.listener(move |this, _, _, cx| this.act(cx, |session, cx| session.remove_queued(at, cx)))),
            ),
            None => rows.extend(place.map(|place| {
                action("queue", Lucide::ListEnd, "Add to queue", p).on_click(cx.listener(move |this, _, window, cx| {
                    this.enqueue(vec![place], false, window, cx);
                }))
            })),
        }
        let (heart, like) = if liked { (Lucide::HeartOff, "Unlike") } else { (Lucide::Heart, "Like") };
        rows.push(action("like", heart, like, p).on_click(cx.listener(move |this, _, _, cx| {
            let key = key.clone();
            this.act(cx, |session, cx| session.toggle_like(key, cx));
        })));
        if there {
            let track = Box::new(track.clone());
            rows.push(action("add-to", Lucide::ListPlus, "Add to playlist", p).on_click(cx.listener(move |this, _, window, cx| {
                if !std::mem::replace(&mut this.done, true) {
                    this.hub.sheet(Sheet::AddTo(track.clone()), window, cx);
                }
            })));
        }
        rows.extend(album.map(|page| {
            action("album", Lucide::Disc3, "Go to album", p)
                .on_click(cx.listener(move |this, _, window, cx| this.open(page.clone(), window, cx)))
        }));
        rows.extend(artist.map(|page| {
            action("artist", Lucide::MicVocal, "Go to artist", p)
                .on_click(cx.listener(move |this, _, window, cx| this.open(page.clone(), window, cx)))
        }));
        // Of the song that is on: how it plays, and when the music is to stop.
        if session.is_current(track) {
            let row = |id: &'static str, icon: Lucide, label: &'static str, sheet: Sheet| {
                action(id, icon, label, p).on_click(cx.listener(move |this, _, window, cx| {
                    if !std::mem::replace(&mut this.done, true) {
                        this.hub.sheet(sheet.clone(), window, cx);
                    }
                }))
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

    // ---- Several songs --------------------------------------------------

    fn draw_songs(&self, title: SharedString, under: SharedString, keys: &Rc<Vec<TrackKey>>, p: Palette, cx: &mut Context<Self>) -> Div {
        let picture = collage(&self.covers, &title, px(56.), px(11.));
        let row = |id: &'static str, icon, label, does: fn(&mut Self, Vec<usize>, &mut Window, &mut Context<Self>)| {
            let keys = keys.clone();
            action(id, icon, label, p).on_click(cx.listener(move |this, _, window, cx| {
                let places = this.hub.session.read(cx).held(&keys);
                if places.is_empty() {
                    this.finish(cx);
                } else {
                    does(this, places, window, cx);
                }
            }))
        };
        let rows = [
            row("play-next", Lucide::ListStart, "Play next", |this, places, window, cx| this.enqueue(places, true, window, cx)),
            row("queue", Lucide::ListEnd, "Add to queue", |this, places, window, cx| this.enqueue(places, false, window, cx)),
            row("shuffle", Lucide::Shuffle, "Shuffle", |this, places, _, cx| this.act(cx, |session, cx| session.play_mixed(places, cx))),
        ];
        v_flex().child(head(Some(picture), title, under, p)).child(rule(p)).children(rows)
    }

    /// Somebody who listens along would be lost by these songs.
    fn draw_loses(&self, lost: &Lost, songs: &Rc<Vec<TrackKey>>, next: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let songs = songs.clone();
        let no = parts::pill("add-not", None, "Don't add", false, p).on_click(cx.listener(|this, _, _, cx| {
            this.finish(cx);
        }));
        let yes = parts::pill("add-anyway", None, "Add anyway", true, p).on_click(cx.listener(move |this, _, _, cx| {
            this.act(cx, |session, cx| {
                let places = session.held(&songs);
                if !places.is_empty() {
                    session.enqueue(places, next, cx);
                }
            });
        }));
        question(lost.title(), lost.text(), no, yes, p)
    }

    // ---- Into a playlist ------------------------------------------------

    /// Where a name is wanted there is a field from here on.
    fn ask_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            InputState::new(window, cx).autocapitalize(Autocapitalize::Sentences).input_action(TextInputAction::Done)
        });
        let entered = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.named(window, cx);
            }
        });
        typing::focus(&name, window, cx);
        self.name = Some((name, entered));
        cx.notify();
    }

    /// The name is there: do what it was asked for.
    fn named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = &self.name else { return };
        let name = field.read(cx).value().trim().to_string();
        if name.is_empty() {
            typing::focus(field, window, cx);
            return;
        }
        window.blur(cx);
        match self.sheet.clone() {
            Sheet::AddTo(track) => self.act(cx, |session, cx| {
                // First, so that it gives way to what is said when it goes wrong.
                session.say(format!("Added to {name}"), cx);
                session.new_playlist(&name, Some(track.key()), cx);
            }),
            Sheet::Name { on_done, .. } => {
                if self.finish(cx) {
                    on_done(name, window, cx);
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
        self.draw_name(name, "Create", p, window, cx).into_any_element()
    }

    /// The field for a name, with the button for when it is there.
    fn draw_name(&self, name: &Entity<InputState>, button: &'static str, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        let field = Field {
            label: "Name",
            state: name,
            content: None,
            dots: false,
            wrong: false,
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

    fn draw_add_to(&self, track: &Track, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let key = track.key();
        let rows = self.lists.iter().enumerate().map(|(n, list)| {
            let (key, id) = (key.clone(), list.id.clone());
            parts::row(("playlist", n), false, p)
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.hub.session.update(cx, |session, cx| session.toggle_in_playlist(&id, &key, cx));
                    this.list_playlists(cx);
                    cx.notify();
                }))
                .child(collage(&list.covers, &list.name, px(46.), px(9.)))
                .child(parts::two_lines(list.name.clone(), songs(list.count), p.on_surface, p))
                .child(tick(list.holds, p).mr(px(2.)))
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
                    .child(parts::quiet(format!("{} / {}", track.title, track.artist), p).mt(px(2.)).truncate()),
            )
            .child(self.draw_new_playlist(p, window, cx))
            .child(self.draw_scrolled(room, rows))
            .when(!typing, |sheet| {
                sheet.child(
                    h_flex().px(SIDE).pt(px(14.)).child(parts::pill("done", None, "Done", true, p).on_click(cx.listener(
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
            let no = parts::pill("keep", None, "Keep it", false, p).on_click(cx.listener(|this, _, _, cx| {
                this.finish(cx);
            }));
            let yes = parts::pill("remove-now", None, "Remove", true, p).bg(p.error).text_color(p.surface).on_click(
                cx.listener(move |this, _, _, cx| this.act(cx, |session, cx| session.remove_source(&id, cx))),
            );
            return sheet.child(rule(p)).child(question("Remove this source?", text, no, yes, p));
        }

        let again = source.clone();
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
            .when(session.can_switch() && !session.is_shown(id), |sheet| {
                let id = id.to_string();
                sheet.child(action("show", Lucide::Eye, "Show this source", p).on_click(cx.listener(move |this, _, _, cx| {
                    this.act(cx, |session, cx| session.show_source(&id, cx));
                })))
            })
            // One that is not shown is read when it is.
            .when(session.is_shown(id), |sheet| {
                sheet.child(action("again", Lucide::RefreshCw, "Read again", p).on_click(cx.listener(move |this, _, _, cx| {
                    let source = again.clone();
                    this.act(cx, |session, cx| session.sync(source, cx));
                })))
            })
            .child(action_in("remove", Lucide::Trash, "Remove", p.error, p.error, p).on_click(cx.listener(|this, _, _, cx| {
                this.sure = true;
                cx.notify();
            })))
    }

    /// All of them, to switch to another.
    fn draw_sources(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let rows = session.sources.iter().enumerate().map(|(n, source)| {
            let id = source.id.clone();
            parts::row(("source", n), false, p)
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| this.act(cx, |session, cx| session.show_source(&id, cx))))
                .child(sources::picture(source, p))
                .child(parts::two_lines(session.name_of(&source.id), sources::place_of(session, source), p.on_surface, p))
                .when(session.is_shown(&source.id), |row| row.child(tick(true, p).mr(px(2.))))
        });
        let rows: Vec<_> = rows.collect();
        let quiet = p.on_surface_variant;
        v_flex()
            .child(parts::headline("Your sources", 23.).px(SIDE).pb(px(8.)))
            .children(rows)
            .child(rule(p))
            .child(
                action_in("manage-sources", Lucide::Settings, "Manage sources", quiet, quiet, p)
                    .on_click(cx.listener(|this, _, window, cx| this.open(Page::Sources, window, cx))),
            )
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
            h_flex()
                .id(("option", n))
                .h(px(50.))
                .px(px(24.))
                .gap(px(14.))
                .text_size(px(15.))
                .active(move |row| row.bg(p.pressed()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // Away first: what is picked may bring up another sheet.
                    if this.finish(cx) {
                        on_pick(n, window, cx);
                    }
                }))
                .child(div().flex_1().min_w_0().truncate().child(option.clone()))
                .when(n == chosen, |row| row.child(tick(true, p)))
        });
        let rows: Vec<_> = rows.collect();
        v_flex().child(parts::headline(title, 23.).px(SIDE).pb(px(8.))).children(rows)
    }
}

impl Render for SheetView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        match self.sheet.clone() {
            Sheet::Song { track, queued } => self.draw_song(&track, queued, p, cx),
            Sheet::AddTo(track) => self.draw_add_to(&track, p, window, cx),
            Sheet::Songs { title, under, songs } => self.draw_songs(title, under, &songs, p, cx),
            Sheet::Loses { lost, songs, next } => self.draw_loses(&lost, &songs, next, p, cx),
            Sheet::Source(id) => self.draw_source(&id, p, cx),
            Sheet::Sources => self.draw_sources(p, cx),
            Sheet::Dictionary => self.draw_dictionary(p, cx),
            // These have views of their own.
            Sheet::Visual | Sheet::Timing | Sheet::Path | Sheet::Tune | Sheet::People => v_flex(),
            Sheet::Name { title, button, .. } => {
                let field = self.name.as_ref().map(|(name, _)| self.draw_name(name, button, p, window, cx));
                v_flex().child(parts::headline(title, 23.).px(SIDE).pb(px(8.))).children(field)
            }
            Sheet::Pick { title, options, chosen, on_pick } => self.draw_pick(title, &options, chosen, on_pick, p, cx),
        }
    }
}

// ---- Parts ----------------------------------------------------------------

/// What the sheet is about, at its top.
fn head(picture: Option<AnyElement>, title: impl Into<SharedString>, under: impl Into<SharedString>, p: Palette) -> Div {
    h_flex().px(SIDE).py(px(7.)).gap_3().children(picture).child(
        v_flex()
            .flex_1()
            .min_w_0()
            .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).line_height(relative(1.3)).line_clamp(2).child(title.into()))
            .child(div().truncate().text_size(px(12.5)).text_color(p.on_surface_variant).child(under.into())),
    )
}

/// Something that is asked before it is done, with the two answers.
fn question(
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    no: Stateful<Div>,
    yes: Stateful<Div>,
    p: Palette,
) -> Div {
    v_flex()
        .px(SIDE)
        .pt(px(8.))
        .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(title.into()))
        .child(parts::quiet(text, p).mt(px(2.)).line_height(relative(1.5)))
        .child(h_flex().mt(px(16.)).gap(px(10.)).child(no).child(yes))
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

pub(super) fn tick(on: bool, p: Palette) -> Div {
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

/// Where a song queued at `from` has to go to follow the one at `playing`.
/// One from before it makes the playing song move up by one as it leaves.
fn next_place(from: usize, playing: usize) -> usize {
    if from < playing { playing } else { playing + 1 }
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
    use super::{Held, answers, next_place};
    use crate::order;

    #[test]
    fn a_queued_song_goes_right_after_the_playing_one() {
        for (playing, from) in [(1, 3), (2, 0), (0, 1), (3, 2)] {
            let mut queue = vec!["a", "b", "c", "d"];
            let (now, song) = (queue[playing], queue[from]);
            let at = order::moved(&mut queue, playing, from, next_place(from, playing)).unwrap_or(playing);
            assert_eq!((queue[at], queue[at + 1]), (now, song), "from {from} with {playing} playing");
        }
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

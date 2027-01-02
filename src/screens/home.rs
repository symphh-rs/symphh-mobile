//! The Home tab: what is new in the library, and the way to the sources and
//! the settings. Before there is any music it says how to get some.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::Playlist;
use symphh_engine::home::{self, Section};
use symphh_engine::library::{Album, Track, TrackKey};
use symphh_engine::words::plural;

use super::lists::{self, GAP, TILE, facts};
use super::{Hub, Page, Sheet, along};
use crate::mixes::Mix;
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{PHONE_MUSIC, Session, Status, Tab};

/// How many Home shows of each kind.
const ALBUMS: usize = 20;
const JUMPS: usize = 8;
const PICKED: usize = 12;
const MOST: usize = 5;
const LIKED: usize = 6;
const SONGS: usize = 12;
/// The covers of the albums to explore: how many beside each other, and in
/// how many rows.
const ACROSS: usize = 3;
const ROWS: usize = 2;

/// What the page has from top to bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Head,
    /// A whole section: its name and a row or a few tiles under it.
    Whole(Section),
    /// The name of a section that goes on with songs, each on a line.
    Heading(Section),
    Song(Section, usize),
    End,
}

/// What Home was made from. Another of any of it, and it is made again.
#[derive(PartialEq)]
struct Made {
    library: u64,
    history: u64,
    liked: Vec<TrackKey>,
    own: Vec<Playlist>,
    /// How many playlists the servers keep.
    servers: usize,
    sections: Vec<home::Saved>,
}

/// Albums or songs of a section, as places in the library.
type Places = Rc<Vec<usize>>;

pub struct Home {
    hub: Hub,
    scroll: lists::Lines,
    rows: HashMap<Section, ScrollHandle>,
    /// The session has changed since the rest was made: see `refresh`.
    stale: bool,
    made: Option<Made>,
    lines: Vec<Line>,
    places: HashMap<Section, Places>,
    /// How often each of the most played songs was.
    plays: Vec<u32>,
    /// Albums and artists picked by chance, by name. They stay until the app
    /// is started again or another source is shown.
    dealt: HashMap<Section, Vec<(String, String)>>,
    _watching: Subscription,
}

fn album_key(album: &Album) -> (String, String) {
    (album.artist.clone(), album.title.clone())
}

impl Home {
    pub fn new(hub: Hub, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = cx.observe(&hub.session, |this, _, _| this.stale = true);
        Self {
            hub,
            scroll: lists::new_list().with_buttons(),
            rows: HashMap::new(),
            stale: true,
            made: None,
            lines: Vec::new(),
            places: HashMap::new(),
            plays: Vec::new(),
            dealt: HashMap::new(),
            _watching: watching,
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let session = self.hub.session.read(cx);
        let made = Made {
            library: session.library_rev,
            history: session.history_rev,
            liked: session.collections.liked.clone(),
            own: session.collections.playlists.clone(),
            servers: session.shown_sources().filter_map(|source| Some(session.playlists.get(&source.id)?.lists.len())).sum(),
            sections: session.settings.home.clone(),
        };
        if self.made.as_ref() == Some(&made) {
            return;
        }
        self.made = Some(made);
        self.lines = vec![Line::Head];
        self.places.clear();
        for (section, _) in home::arranged(&session.settings.home).into_iter().filter(|(_, on)| *on) {
            let places = self.places_of(section, cx);
            // A section with nothing to show is left out.
            if places.is_empty() && section != Section::Playlists {
                continue;
            }
            match section {
                Section::MostPlayed | Section::LikedLately | Section::NewTracks => {
                    self.lines.push(Line::Heading(section));
                    self.lines.extend((0..places.len()).map(|n| Line::Song(section, n)));
                }
                _ => self.lines.push(Line::Whole(section)),
            }
            self.places.insert(section, Rc::new(places));
        }
        self.lines.push(Line::End);
        lists::resize(&self.scroll, self.lines.len(), |n| match self.lines[n] {
            Line::Whole(_) => px(66.) + lists::tile_height(lists::TILE),
            Line::Song(..) => parts::row_height(),
            Line::Head | Line::Heading(_) => px(66.),
            Line::End => lists::END,
        });
    }

    /// What a section shows, as places in the library.
    fn places_of(&mut self, section: Section, cx: &mut Context<Self>) -> Vec<usize> {
        let session = self.hub.session.read(cx);
        let (library, history) = (&session.library, session.history());
        match section {
            Section::Featured => self.dealt_from(section, 1, cx),
            Section::Explore => {
                let mut albums = self.dealt_from(section, ACROSS * ROWS, cx);
                albums.truncate(home::whole_rows(albums.len(), ACROSS));
                albums
            }
            Section::Artists => self.dealt_from(section, PICKED, cx),
            Section::JumpBackIn => home::recent_albums(library, history, JUMPS),
            Section::RecentlyAdded => library.recent_albums.iter().take(ALBUMS).copied().collect(),
            Section::RecentlyPlayed => home::recent_albums(library, history, ALBUMS),
            Section::MostPlayed => {
                let most = home::most_played(library, history, MOST);
                self.plays = most.iter().map(|(_, count)| *count).collect();
                most.into_iter().map(|(track, _)| track).collect()
            }
            Section::RecentlyReleased => home::released(library, ALBUMS),
            Section::LikedLately => home::liked_lately(library, &session.collections.liked, LIKED),
            Section::NewTracks => library.recent_tracks.iter().take(SONGS).copied().collect(),
            // These are not songs or albums, and are looked up as they are drawn.
            Section::Playlists => Vec::new(),
        }
    }

    /// Albums or artists picked by chance. The same as before, as far as they
    /// are still there.
    fn dealt_from(&mut self, section: Section, most: usize, cx: &mut Context<Self>) -> Vec<usize> {
        let artists = section == Section::Artists;
        let names = |session: &Session| -> Vec<(String, String)> {
            let library = &session.library;
            match artists {
                true => library.artists.iter().map(|artist| (artist.name.clone(), String::new())).collect(),
                false => library.albums.iter().take(library.shown_albums).map(album_key).collect(),
            }
        };
        let session = self.hub.session.read(cx);
        let now = names(session);
        let known = self.dealt.get(&section).filter(|picked| !picked.is_empty());
        if let Some(found) = known.and_then(|picked| home::found_again(picked, now.iter().cloned())) {
            return found;
        }
        // The banner wants an album that has a cover, if there is any.
        let library = &session.library;
        let covered = |&place: &usize| section != Section::Featured || library.albums[place].cover.is_some();
        let mut from: Vec<usize> = (0..now.len()).filter(covered).collect();
        if from.is_empty() {
            from = (0..now.len()).collect();
        }
        let picked = self.hub.session.update(cx, |session, _| home::picks(from.len(), most, |below| session.roll(below)));
        let places: Vec<usize> = picked.into_iter().map(|pick| from[pick]).collect();
        self.dealt.insert(section, places.iter().map(|&place| now[place].clone()).collect());
        places
    }

    fn line(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.lines.get(n).copied().unwrap_or(Line::End) {
            Line::Head => self.draw_head(cx).into_any_element(),
            Line::Heading(section) => self.draw_heading(section, cx).into_any_element(),
            Line::Whole(section) => self.draw_section(section, window, cx),
            Line::Song(section, n) => {
                let Some(places) = self.places.get(&section) else { return div().into_any_element() };
                let row = match section {
                    Section::MostPlayed => {
                        let plays = self.plays.get(n).copied().unwrap_or_default() as usize;
                        let under = |track: &Track| facts([track.artist.clone(), plural(plays, "play")]);
                        lists::song(("most-played", n), places, n, |_| None, under, &self.hub, cx)
                    }
                    Section::LikedLately => self.hub.song(("liked-lately", n), places, n, None, cx),
                    _ => self.hub.song(("new", n), places, n, None, cx),
                };
                div().w_full().child(row).into_any_element()
            }
            Line::End => div().h(lists::END).into_any_element(),
        }
    }

    fn draw_section(&mut self, section: Section, window: &Window, cx: &App) -> AnyElement {
        let places = self.places.get(&section).cloned().unwrap_or_default();
        let scroll = self.rows.entry(section).or_default().clone();
        let strip = |id: &'static str, under: fn(&Album) -> String| {
            lists::album_strip(id, &places, &scroll, &self.hub, under, window, cx)
        };
        let by: fn(&Album) -> String = |album| album.artist.clone();
        let body = match section {
            // It speaks for itself.
            Section::Featured => return places.first().map_or(div().into_any_element(), |&album| self.draw_banner(album, cx)),
            Section::JumpBackIn => self.draw_jumps(&places, &scroll, window, cx),
            Section::RecentlyAdded => strip("home-added", by),
            Section::RecentlyPlayed => strip("home-played", by),
            Section::Explore => self.draw_covers(&places, window, cx),
            Section::RecentlyReleased => {
                strip("home-released", |album| facts([album.year.map(|year| year.to_string()).unwrap_or_default(), album.artist.clone()]))
            }
            Section::Artists => self.draw_artists(&places, &scroll, cx),
            Section::Playlists => match self.draw_playlists(&scroll, cx) {
                Some(row) => row,
                None => return div().into_any_element(),
            },
            Section::MostPlayed | Section::LikedLately | Section::NewTracks => return div().into_any_element(),
        };
        div().w_full().child(self.draw_heading(section, cx)).child(body).into_any_element()
    }

    /// One album from the library, to be reminded of it.
    fn draw_banner(&self, place: usize, cx: &App) -> AnyElement {
        let p = cx.m3();
        let Some(album) = self.hub.session.read(cx).library.albums.get(place) else { return div().into_any_element() };
        let page = Page::Album { artist: album.artist.clone(), title: album.title.clone() };
        let (open, play, menu, songs) = (self.hub.clone(), self.hub.clone(), self.hub.clone(), album.tracks.clone());
        let year = album.year.map(|year| year.to_string()).unwrap_or_default();
        let card = h_flex()
            .id("featured")
            .mx(px(12.))
            .mt(px(22.))
            .p(px(14.))
            .gap(px(16.))
            .rounded(px(24.))
            .bg(p.surface_container_low)
            .active(move |card| card.bg(p.surface_container_high))
            .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
            .map(|card| parts::long_press(card, move |window, cx| lists::album_menu(&menu, place, window, cx)))
            .child(parts::cover(album.cover.as_ref(), &album.title, px(124.), px(16.)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(p.primary).child("From your library"),
                    )
                    .child(parts::headline(album.title.clone(), 20.).mt(px(3.)).line_clamp(2).text_ellipsis())
                    .child(lists::small(facts([album.artist.clone(), year]), p).mt(px(2.)))
                    .child(
                        parts::pill("featured-play", Some(Lucide::Play), "Play", true, p)
                            .flex_none()
                            .h(px(38.))
                            .mt(px(11.))
                            .w(px(104.))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                play.session.update(cx, |session, cx| session.play(songs.clone(), 0, cx));
                            }),
                    ),
            );
        div().w_full().child(card).into_any_element()
    }

    /// The name of a section, which leads to all of what is in it.
    fn draw_heading(&self, section: Section, cx: &App) -> Stateful<Div> {
        let p = cx.m3();
        let hub = self.hub.clone();
        let leads = section != Section::Playlists || hub.session.read(cx).own.shows_tab(Tab::Playlists);
        h_flex()
            .id(("heading", section as usize))
            .w_full()
            .pl(SIDE)
            .pr(px(14.))
            .pt(px(32.))
            .pb(px(12.))
            .justify_between()
            .child(parts::headline(section.name(), 22.).font_weight(FontWeight::SEMIBOLD))
            .when(leads, |heading| {
                heading
                    .active(|heading| heading.opacity(0.6))
                    .on_click(move |_, window, cx| match section {
                        Section::LikedLately => hub.open(Page::Liked, window, cx),
                        Section::Playlists => hub.tab(Tab::Playlists, window, cx),
                        section => hub.open(Page::Section(section), window, cx),
                    })
                    .child(parts::icon(Lucide::ChevronRight, 23., p.primary))
            })
    }

    /// The albums heard last, each on a card that has its cover twice: whole,
    /// and as what is behind it.
    fn draw_jumps(&self, places: &[usize], scroll: &ScrollHandle, window: &Window, cx: &App) -> AnyElement {
        const HIGH: Pixels = px(108.);
        const ROUND: Pixels = px(20.);
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        // One and the beginning of the next.
        let wide = (window.viewport_size().width * 0.8).min(px(360.));
        let back = p.surface_container_high;
        let one = |&place: &usize| {
            let album = session.library.albums.get(place)?;
            let page = Page::Album { artist: album.artist.clone(), title: album.title.clone() };
            let (open, menu) = (self.hub.clone(), self.hub.clone());
            let behind = album.cover.clone().map(|cover| {
                img(cover).absolute().top_0().left_0().size_full().rounded(ROUND).object_fit(ObjectFit::Cover).opacity(0.5)
            });
            let card = div()
                .id(("jump", place))
                .relative()
                .flex()
                .flex_none()
                .w(wide)
                .h(HIGH)
                .rounded(ROUND)
                .bg(back)
                .active(|card| card.opacity(0.8))
                .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
                .map(|card| parts::long_press(card, move |window, cx| lists::album_menu(&menu, place, window, cx)))
                .children(behind)
                // The words stand at its foot, where it is nearly plain.
                .child(div().absolute().top_0().left_0().size_full().rounded(ROUND).bg(linear_gradient(
                    0.,
                    linear_color_stop(back.opacity(0.97), 0.18),
                    linear_color_stop(back.opacity(0.15), 1.),
                )))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .size(HIGH)
                        .child(parts::cover(album.cover.as_ref(), &album.title, HIGH, ROUND))
                        .child(lists::play_over(lists::is_on(session, album), album.tracks.clone(), &self.hub, p)),
                )
                .child(
                    v_flex()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .justify_end()
                        .px(px(14.))
                        .pb(px(12.))
                        .child(
                            div()
                                .text_size(px(15.5))
                                .line_height(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(album.title.clone()),
                        )
                        .child(lists::small(album.artist.clone(), p).text_color(p.on_surface.opacity(0.75))),
                );
            Some(card.into_any_element())
        };
        sideways("home-jumps", scroll, places.iter().filter_map(one).collect())
    }

    /// Nothing but covers, side by side over the whole width.
    fn draw_covers(&self, places: &[usize], window: &Window, cx: &App) -> AnyElement {
        const BETWEEN: Pixels = px(8.);
        let library = &self.hub.session.read(cx).library;
        let wide = (window.viewport_size().width - SIDE * 2. - BETWEEN * (ACROSS - 1) as f32) / ACROSS as f32;
        let one = |&place: &usize| {
            let album = library.albums.get(place)?;
            let page = Page::Album { artist: album.artist.clone(), title: album.title.clone() };
            let (open, menu) = (self.hub.clone(), self.hub.clone());
            let one = div()
                .id(("explore", place))
                .flex_none()
                .active(|one| one.opacity(0.75))
                .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
                .map(|one| parts::long_press(one, move |window, cx| lists::album_menu(&menu, place, window, cx)))
                .child(parts::cover(album.cover.as_ref(), &album.title, wide, px(16.)));
            Some(one)
        };
        let rows = places.chunks(ACROSS).map(|row| div().flex().w_full().gap(BETWEEN).children(row.iter().filter_map(one)));
        v_flex().w_full().px(SIDE).gap(BETWEEN).children(rows).into_any_element()
    }

    /// Buttons that each play a hand of songs dealt from the library.
    fn draw_mixes(&self, p: Palette) -> Div {
        const MIXES: [(&str, Lucide, Mix); 3] = [
            ("Song mix", Lucide::Shuffle, Mix::Songs),
            ("Album mix", Lucide::Disc3, Mix::Albums),
            ("Decade mix", Lucide::CalendarDays, Mix::Decade),
        ];
        h_flex().w_full().px(SIDE).pt(px(20.)).gap(px(10.)).children(MIXES.map(|(name, icon, mix)| {
            let session = self.hub.session.clone();
            v_flex()
                .id(name)
                .flex_1()
                .min_w_0()
                .h(px(80.))
                .items_center()
                .justify_center()
                .gap(px(7.))
                .rounded(px(20.))
                .bg(p.primary_container)
                .text_color(p.on_primary_container)
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .active(|button| button.opacity(0.75))
                .on_click(move |_, _, cx| session.update(cx, |session, cx| session.play_mix(mix, cx)))
                .child(parts::icon(icon, 25., p.on_primary_container))
                .child(name)
        }))
    }

    fn draw_artists(&self, places: &[usize], scroll: &ScrollHandle, cx: &App) -> AnyElement {
        const WIDE: Pixels = px(104.);
        let library = &self.hub.session.read(cx).library;
        let one = |&place: &usize| {
            let name = library.artists.get(place)?.name.clone();
            let (open, menu, page) = (self.hub.clone(), self.hub.clone(), Page::Artist(name.clone()));
            let one = v_flex()
                .id(("home-artist", place))
                .flex_none()
                .w(WIDE)
                .items_center()
                .active(|one| one.opacity(0.75))
                .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
                .map(|one| parts::long_press(one, move |window, cx| lists::artist_menu(&menu, place, window, cx)))
                .child(lists::artist_picture(library, place, WIDE))
                .child(named(name).text_center());
            Some(one.into_any_element())
        };
        sideways("home-artists", scroll, places.iter().filter_map(one).collect())
    }

    /// The liked songs, your own playlists, and the servers'. Nothing where
    /// there are none.
    fn draw_playlists(&self, scroll: &ScrollHandle, cx: &App) -> Option<AnyElement> {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        let library = &session.library;
        let mut tiles = Vec::new();
        let mut add = |name: String, songs: usize, held: Vec<usize>, page: Page, picture: AnyElement| {
            let open = self.hub.clone();
            tiles.push(
                v_flex()
                    .id(("home-playlist", tiles.len()))
                    .flex_none()
                    .w(TILE)
                    .active(|tile| tile.opacity(0.75))
                    .on_click(move |_, window, cx| open.open(page.clone(), window, cx))
                    .child(div().relative().flex_none().size(TILE).child(picture).when(!held.is_empty(), |all| {
                        all.child(lists::play_over(None, held, &self.hub, p))
                    }))
                    .child(named(name))
                    .child(lists::small(plural(songs, "song"), p))
                    .into_any_element(),
            );
        };
        let picture = |held: &[usize]| lists::collage(library, &lists::faces(library, held), TILE, px(16.), p);
        let liked = session.liked();
        if !liked.is_empty() {
            add("Liked songs".into(), liked.len(), liked.clone(), Page::Liked, lists::sign(Lucide::Heart, TILE, px(16.), p.primary, p.on_primary));
        }
        for list in session.own_playlists() {
            let held = session.held(&list.tracks);
            let face = picture(&held);
            add(list.name.clone(), held.len(), held, Page::Playlist(list.id.clone()), face);
        }
        for source in session.shown_sources() {
            for list in session.playlists.get(&source.id).into_iter().flat_map(|kept| &kept.lists) {
                let held = session.server_playlist(&source.id, &list.id).unwrap_or_default();
                let page = Page::ServerPlaylist { source: source.id.clone(), id: list.id.clone() };
                let face = picture(&held[..held.len().min(1)]);
                add(list.name.clone(), list.songs, held, page, face);
            }
        }
        (!tiles.is_empty()).then(|| sideways("home-playlists", scroll, tiles))
    }

    /// The source that is shown, where there are others. A tap brings them up.
    fn draw_switcher(&self, p: Palette, cx: &App) -> Option<Stateful<Div>> {
        let session = self.hub.session.read(cx);
        let shown = session.settings.one_source(&session.sources).filter(|_| session.can_switch())?;
        let hub = self.hub.clone();
        let pill = h_flex()
            .min_w_0()
            .h(px(34.))
            .pl(px(15.))
            .pr(px(10.))
            .gap(px(5.))
            .rounded_full()
            .bg(p.surface_container_high)
            .text_size(px(13.5))
            .font_weight(FontWeight::MEDIUM)
            .child(div().min_w_0().truncate().child(session.name_of(&shown.id)))
            .child(parts::icon(Lucide::ChevronDown, 16., p.on_surface_variant).flex_none());
        // Higher than it looks, for a thumb.
        let target = h_flex().id("switch-source").min_w_0().h(parts::TOUCH).active(|pill| pill.opacity(0.7)).child(pill);
        Some(target.on_click(move |_, window, cx| hub.sheet(Sheet::Sources, window, cx)))
    }

    /// The name of the page with the two icons, which source is shown, how much
    /// music there is, and what of it is still missing.
    fn draw_head(&self, cx: &App) -> Div {
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        let library = &session.library;
        let counts = (library.shown_tracks > 0).then(|| {
            let sources = match session.can_switch() {
                true => String::new(),
                false => plural(session.shown_sources().count(), "source"),
            };
            facts([sources, plural(library.shown_albums, "album"), plural(library.shown_tracks, "track")])
        });
        let news = counts.is_some().then(|| unread(session)).into_iter().flatten().map(|(text, _)| text);
        let icon = |id: &'static str, name: Lucide, page: Page| {
            let hub = self.hub.clone();
            parts::icon_button(id, name, p.on_surface_variant, p)
                .on_click(move |_, window, cx| hub.open(page.clone(), window, cx))
        };
        let sources = icon("sources", Lucide::Server, Page::Sources);
        let settings = icon("settings", Lucide::Settings, Page::Settings);
        let people = along::button(&self.hub, session, p);
        let shown = counts.is_some();
        let own = &session.own;
        let sign = own.home_sign && shown;
        let lines = counts.into_iter().chain(news).map(|line| {
            parts::quiet(line, p).px(SIDE).line_height(relative(1.4)).when(sign, |line| line.w_full().text_center())
        });
        v_flex()
            .w_full()
            .pt(px(6.))
            .map(|head| match sign {
                // The app's sign in the middle, and icons on each side, which
                // has room for two whether they are there or not.
                true => head.child(
                    h_flex()
                        .w_full()
                        .px(px(12.))
                        .items_start()
                        .justify_between()
                        .child(h_flex().flex_none().w(parts::TOUCH * 2.).child(sources))
                        .child(svg().path("icons/symphh.svg").mt(px(12.)).mb(px(8.)).size(px(100.)).text_color(p.primary))
                        .child(h_flex().flex_none().w(parts::TOUCH * 2.).justify_end().children(people).child(settings)),
                ),
                false => head.child(
                    h_flex().w_full().pl(SIDE).pr(px(16.)).child(parts::headline("Home", 30.).flex_1()).child(sources).children(people).child(settings),
                ),
            })
            .children(self.draw_switcher(p, cx).map(|pill| {
                h_flex().w_full().px(SIDE).when(sign, |row| row.justify_center()).child(pill)
            }))
            .children(lines)
            .when(shown && own.home_mixes, |head| head.child(self.draw_mixes(p)))
    }

    /// Nothing was added yet: what sympHH can play, to begin with either.
    fn draw_first_start(&self, p: Palette, cx: &App) -> Div {
        let phone = format!("Plays the songs in {}.", self.hub.session.read(cx).place.music_folder());
        let (server, music) = (self.hub.clone(), self.hub.clone());
        v_flex()
            .w_full()
            .child(
                v_flex()
                    .w_full()
                    .items_center()
                    .text_center()
                    .px(px(34.))
                    .pt(px(74.))
                    .pb(px(22.))
                    .child(svg().path("icons/symphh.svg").size(px(92.)).text_color(p.primary))
                    .child(parts::headline("Add your music", 25.).mt(px(14.)))
                    .child(
                        parts::quiet("Start with one of these. The other can be added later, under Sources.", p)
                            .mt(px(6.))
                            .max_w(px(250.))
                            .line_height(relative(1.5)),
                    ),
            )
            .child(
                way_in("add-server", Lucide::Server, "Add server", "Plays your library from Navidrome, Jellyfin or another Subsonic server.", p)
                    .on_click(move |_, window, cx| server.open(Page::AddServer, window, cx)),
            )
            .child(way_in("phone-music", Lucide::Folder, "Phone music", phone, p).on_click(move |_, _, cx| {
                music.session.update(cx, |session, cx| session.add_phone_music(cx));
            }))
            .child(div().h(lists::END))
    }
}

/// The name under a picture in a row.
fn named(name: String) -> Div {
    div()
        .w_full()
        .mt(px(7.))
        .truncate()
        .text_size(px(14.))
        .line_height(relative(1.4))
        .font_weight(FontWeight::MEDIUM)
        .child(name)
}

/// Pictures in a row that a finger moves sideways.
fn sideways(id: &'static str, scroll: &ScrollHandle, all: Vec<AnyElement>) -> AnyElement {
    h_flex()
        .id(id)
        .w_full()
        .items_start()
        .overflow_x_scroll()
        // Or a finger moving up the page would move the row sideways.
        .restrict_scroll_to_axis()
        .track_scroll(scroll)
        .child(div().flex_none().w(SIDE).h(px(1.)))
        .children(all.into_iter().map(|one| div().flex_none().mr(GAP).child(one)))
        .child(div().flex_none().w(SIDE - GAP).h(px(1.)))
        .into_any_element()
}

/// One of the ways to begin: an icon, its name, and what it does.
fn way_in(id: &'static str, picture: Lucide, name: &'static str, what: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .mx(px(12.))
        .mt(px(10.))
        .py(px(15.))
        .pl(px(16.))
        .pr(px(14.))
        .gap(px(14.))
        .rounded(px(20.))
        .bg(p.surface_container_low)
        .active(move |style| style.bg(p.surface_container_high))
        .child(lists::sign(picture, px(46.), px(12.), p.surface_container_highest, p.primary))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(15.5)).line_height(relative(1.4)).font_weight(FontWeight::MEDIUM).child(name))
                .child(
                    div()
                        .mt(px(1.))
                        .text_size(px(12.5))
                        .line_height(relative(1.4))
                        .text_color(p.on_surface_variant)
                        .child(what.into()),
                ),
        )
        .child(parts::icon(Lucide::ChevronRight, 20., p.on_surface_variant))
}

/// The sources nothing is known of yet, each with what there is to say about
/// it and whether it is still being read.
fn unread(session: &Session) -> Vec<(String, bool)> {
    session
        .shown_sources()
        .filter(|source| session.songs_of(&source.id).is_none())
        .filter_map(|source| {
            let name = session.name_of(&source.id);
            match session.status.get(&source.id)? {
                Status::Syncing => Some((format!("Reading {name}…"), true)),
                Status::Failed(reason) => Some((format!("{name} could not be read. {reason}"), false)),
                Status::Ready => None,
            }
        })
        .collect()
}

/// What Home says when there are sources and no songs: a few words, and what
/// is behind it.
fn no_songs(session: &Session) -> (&'static str, String) {
    let unread = unread(session);
    let lines = || unread.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join("\n");
    if session.shown_sources().next().is_none() {
        ("Your sources are off", "Switch one on under Sources, the first icon above.".into())
    } else if unread.iter().any(|(_, reading)| *reading) {
        ("Your music is on its way", lines())
    } else if !unread.is_empty() {
        ("Your music could not be read", lines())
    } else if session.can_switch() && !session.is_shown(PHONE_MUSIC) {
        ("No songs yet", "There are none in this source.".into())
    } else {
        ("No songs yet", format!("For music on this phone, put songs in {} and come back here.", session.place.music_folder()))
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        if self.scroll.begin_anew(&self.hub, cx) {
            self.rows.clear();
        }
        let p = cx.m3();
        let session = self.hub.session.read(cx);
        if session.library.shown_tracks > 0 {
            return lists::draw(&self.scroll, &self.hub, Self::line, window, cx);
        }
        let body = if session.sources.is_empty() {
            self.draw_first_start(p, cx)
        } else {
            let (title, text) = no_songs(session);
            parts::empty(Lucide::Music, title, text, p).pt(px(110.))
        };
        div()
            .id("home")
            .size_full()
            .pb(self.hub.room_for_player(window, cx))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .child(self.draw_head(cx))
            .child(body)
            .into_any_element()
    }
}

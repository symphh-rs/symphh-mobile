//! The screens, and what holds them: the four tabs with the pages opened in
//! each, the player at the bottom, and what comes up over them.

mod add_server;
mod album;
mod along;
mod artist;
mod home;
mod library;
mod lists;
mod playing;
mod playlist;
mod playlists;
mod pull;
mod search;
mod section;
mod setting;
mod settings;
mod path_sheet;
mod profiles;
mod sheets;
mod sources;
mod timing_sheet;
mod tune_sheet;
mod visual_sheet;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::home::Section;
use symphh_engine::library::{Library, Track, TrackKey};

use crate::look::covers::Covers;
use crate::look::material::{self, Material as _, Palette, TEXT_FONT};
use crate::look::parts::{self, Lead};
use crate::look::skip::Skip;
use crate::look::touch::pulled;
use crate::phone;
use crate::session::{Lost, MiniButtons, Session, Tab};
use self::pull::{Pull, Pulled};

/// How long a line of news stays on the screen.
const NOTICE: Duration = Duration::from_secs(5);

const TABS: [(Tab, &str, Lucide); 4] = [
    (Tab::Home, "Home", Lucide::House),
    (Tab::Library, "Library", Lucide::Library),
    (Tab::Playlists, "Playlists", Lucide::ListMusic),
    (Tab::Search, "Search", Lucide::Search),
];

/// A page opened over a tab. Named by what it shows and not by its place in
/// the library, which changes whenever a source is read again.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Album { artist: String, title: String },
    Artist(String),
    Liked,
    /// One of your own playlists, by its id.
    Playlist(String),
    ServerPlaylist { source: String, id: String },
    /// All of what Home shows some of.
    Section(Section),
    Sources,
    AddServer,
    Settings,
    /// One group of them.
    Setting(settings::Group),
    /// Equaliser profiles for headphones.
    Profiles,
}

/// A panel that comes up from the bottom.
#[derive(Clone)]
pub enum Sheet {
    /// What can be done with a song. `queued` is its place in the queue, for
    /// one that was pressed there.
    Song { track: Box<Track>, queued: Option<usize> },
    /// Your playlists, to put a song in.
    AddTo(Box<Track>),
    /// What can be done with an album, an artist or a playlist.
    Songs { title: SharedString, under: SharedString, songs: Rc<Vec<TrackKey>> },
    /// What can be done with a source, by its id.
    Source(String),
    /// Your sources, to pick the one that is shown.
    Sources,
    /// Which Japanese dictionary to get.
    Dictionary,
    /// The visualiser's settings, under the picture they change.
    Visual,
    /// The lyrics moved to fit the song, under the lines of them.
    Timing,
    /// What the song goes through on its way to the headphones.
    Path,
    /// How the music plays: speed, volume and the like.
    Tune,
    /// Who else listens to what.
    People,
    /// Somebody who listens along would be lost by songs that are about to go
    /// into the queue. `next`: right after the playing one.
    Loses { lost: Lost, songs: Rc<Vec<TrackKey>>, next: bool },
    /// Asks for a name.
    Name { title: SharedString, button: &'static str, on_done: Rc<dyn Fn(String, &mut Window, &mut App)> },
    /// One of a few.
    Pick {
        title: SharedString,
        options: Rc<Vec<SharedString>>,
        chosen: usize,
        on_pick: Rc<dyn Fn(usize, &mut Window, &mut App)>,
    },
}

/// The small player's height, and how far it floats from what is around it.
const MINI: Pixels = px(60.);
const MINI_GAP: Pixels = px(8.);

/// What each screen is given: the session, and the way to other screens.
#[derive(Clone)]
pub struct Hub {
    pub session: Entity<Session>,
    shell: WeakEntity<Shell>,
    pub over: Rc<Over>,
}

/// What a sheet that goes with a page of the player takes of the screen while
/// it shows, so that the page keeps to the rest.
#[derive(Default)]
pub struct Over {
    /// How far up from the bottom it reaches.
    pub height: Cell<Pixels>,
    /// The words over the visualiser are what is being set.
    pub words: Cell<bool>,
    /// The lyrics are being moved: a tap on a line says that it is sung now.
    pub timing: Cell<bool>,
}

/// What a sheet leaves of the screen over it.
#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    /// Nothing: it is dark, and a tap there puts the sheet away.
    Dark,
    /// The picture, whose settings it has. A tap there does the same.
    Picture,
    /// The lyrics with all they can do.
    Lyrics,
}

/// Each of these is to be called from a tap or the like, never while a screen
/// is being drawn.
impl Hub {
    pub fn open(&self, page: Page, window: &mut Window, cx: &mut App) {
        self.shell.update(cx, |shell, cx| shell.open(page, window, cx)).ok();
    }

    pub fn tab(&self, tab: Tab, window: &mut Window, cx: &mut App) {
        self.shell.update(cx, |shell, cx| shell.pick_tab(tab, window, cx)).ok();
    }

    pub fn back(&self, window: &mut Window, cx: &mut App) {
        self.shell.update(cx, |shell, cx| shell.back(window, cx)).ok();
    }

    pub fn sheet(&self, sheet: Sheet, window: &mut Window, cx: &mut App) {
        self.shell.update(cx, |shell, cx| shell.show_sheet(sheet, window, cx)).ok();
    }

    pub fn close_sheet(&self, cx: &mut App) {
        self.shell.update(cx, |shell, cx| shell.close_sheet(cx)).ok();
    }

    /// Bring the player up over everything, or put it away.
    pub fn now_playing(&self, open: bool, window: &mut Window, cx: &mut App) {
        self.shell.update(cx, |shell, cx| shell.show_playing(open, window, cx)).ok();
    }

    /// How much of a page's end the small player floats over. A page that
    /// scrolls leaves this much free after its last line, and draws on behind
    /// the player: `list(..).pb(..)`. (A `uniform_list` draws nothing in its
    /// padding, so it leaves a hole there.)
    pub fn room_for_player(&self, window: &Window, cx: &App) -> Pixels {
        let shown = self.session.read(cx).current().is_some() && parts::keyboard(window) == px(0.);
        if shown { MINI + MINI_GAP * 2. } else { px(0.) }
    }

    /// The song at `n` of a list was tapped.
    pub fn tapped_song(&self, list: &[usize], n: usize, window: &mut Window, cx: &mut App) {
        let session = self.session.read(cx);
        let asked = list.get(n).copied().filter(|&place| session.tap_queues(place) && session.lost_by(&[place]).is_some());
        if let Some(place) = asked {
            self.enqueue(vec![place], true, window, cx);
            return;
        }
        let was = session.song_no;
        self.session.update(cx, |session, cx| session.tapped(list, n, cx));
        let session = self.session.read(cx);
        if session.own.opens_by_itself && session.song_no != was {
            self.now_playing(true, window, cx);
        }
    }

    /// Put songs of the library in the queue: right after the playing one, or
    /// at the end. Where somebody who listens along would be lost by them, that
    /// is asked about first.
    pub fn enqueue(&self, places: Vec<usize>, next: bool, window: &mut Window, cx: &mut App) {
        let session = self.session.read(cx);
        match session.lost_by(&places) {
            None => self.session.update(cx, |session, cx| session.enqueue(places, next, cx)),
            Some(lost) => {
                // Places may be others by the time there is an answer.
                let songs = places.iter().filter_map(|&place| session.library.tracks.get(place)).map(Track::key);
                let songs = Rc::new(songs.collect());
                self.sheet(Sheet::Loses { lost, songs, next }, window, cx);
            }
        }
    }

    /// A row for the song at `n` of `list`, which holds places in the
    /// library: a tap plays the list from there, a long press opens its menu.
    pub fn song(&self, id: impl Into<ElementId>, list: &Rc<Vec<usize>>, n: usize, lead: Option<Lead>, cx: &App) -> AnyElement {
        let session = self.session.read(cx);
        let Some((place, track)) = list.get(n).and_then(|&place| Some((place, session.library.tracks.get(place)?))) else {
            return div().h(parts::row_height()).into_any_element();
        };
        let lead = lead.unwrap_or_else(|| Lead::Cover(session.library.cover_of(place).cloned()));
        let (hub, list, menu) = (self.clone(), list.clone(), self.clone());
        let pressed = Box::new(track.clone());
        parts::song_row(id, track, lead, track.artist.clone(), session.is_current(track), cx.m3())
            .on_click(move |_, window, cx| hub.tapped_song(&list, n, window, cx))
            .map(|row| {
                parts::long_press(row, move |window, cx| {
                    menu.sheet(Sheet::Song { track: pressed.clone(), queued: None }, window, cx);
                })
            })
            .into_any_element()
    }
}

struct Opened {
    page: Page,
    view: AnyView,
}

/// Something that moves between out of sight (0) and in place (1).
struct Slide {
    at: f32,
    to: f32,
    seen: Instant,
}

impl Slide {
    fn resting(at: f32) -> Self {
        Self { at, to: at, seen: Instant::now() }
    }

    fn go(&mut self, to: f32) {
        self.to = to;
        self.seen = Instant::now();
    }

    /// Move on by the time since the last frame, but never by leaps. True
    /// while it is under way.
    fn step(&mut self) -> bool {
        let passed = self.seen.elapsed().as_secs_f32().min(0.1);
        self.seen = Instant::now();
        self.at = self.to + (self.at - self.to) * (-passed * 16.).exp();
        if (self.at - self.to).abs() < 0.002 {
            self.at = self.to;
        }
        self.at != self.to
    }
}

pub struct Shell {
    hub: Hub,
    covers: Entity<Covers>,
    tab: Tab,
    tabs: [AnyView; 4],
    /// The pages opened in each tab, the one on top last.
    pages: [Vec<Opened>; 4],
    /// The page on top coming in from the side.
    page: Slide,
    playing: Entity<playing::NowPlaying>,
    playing_shown: Slide,
    /// The small player pushed sideways, to another song.
    skip: Skip,
    sheet: Option<AnyView>,
    sheet_leaves: Leaves,
    sheet_shown: Slide,
    /// A finger pulls the sheet down.
    pull: Pull,
    sheet_scroll: ScrollHandle,
    /// And the player.
    player_pull: Pull,
    /// The finger that swiped the player open is still on the screen.
    swiped_open: bool,
    /// How far a swipe back from the screen's edge has got.
    swipe: f32,
    focus: FocusHandle,
    noticed: Option<Instant>,
    /// What `Session::shown_rev` was when the pages were last gone through.
    shown_rev: u64,
    away: bool,
    /// Whether the clock and battery are drawn light. Not told yet: `None`.
    light_clock: Option<bool>,
    _watching: Vec<Subscription>,
}

impl Shell {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub { session: session.clone(), shell: cx.entity().downgrade(), over: Rc::default() };
        let tabs = [
            cx.new(|cx| home::Home::new(hub.clone(), window, cx)).into(),
            cx.new(|cx| library::LibraryTab::new(hub.clone(), window, cx)).into(),
            cx.new(|cx| playlists::Playlists::new(hub.clone(), window, cx)).into(),
            cx.new(|cx| search::Search::new(hub.clone(), window, cx)).into(),
        ];
        let playing = cx.new(|cx| playing::NowPlaying::new(hub.clone(), window, cx));
        let watching = vec![
            cx.observe_in(&session, window, |this, session, window, cx| {
                this.note_notice(&session, window, cx);
                this.close_gone(&session, cx);
                cx.notify();
            }),
            cx.observe_window_appearance(window, |this, window, cx| {
                let theme = this.hub.session.read(cx).settings.theme;
                material::apply_mode(theme, Some(window), cx);
            }),
            cx.on_app_lifecycle({
                let shell = cx.entity().downgrade();
                move |phase, cx| {
                    shell.update(cx, |this, cx| this.lived(phase, cx)).ok();
                }
            }),
        ];
        phone::on_back({
            let shell = cx.entity().downgrade();
            let window = window.window_handle();
            let mut cx = cx.to_async();
            move || {
                let went = window.update(&mut cx, |_, window, cx| shell.update(cx, |shell, cx| shell.went_back(window, cx)));
                matches!(went, Ok(Ok(true)))
            }
        });
        // The line of progress on the small player.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let alive = this.update(cx, |this, cx| {
                    if !this.away && this.playing_shown.at < 1. && this.hub.session.read(cx).playing {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let first = session.read(cx).own.opens_at();
        let mut this = Self {
            hub,
            covers: cx.new(|_| Covers::new()),
            tab: first,
            tabs,
            pages: Default::default(),
            page: Slide::resting(1.),
            playing,
            playing_shown: Slide::resting(0.),
            skip: Skip::new(),
            sheet: None,
            sheet_leaves: Leaves::Dark,
            sheet_shown: Slide::resting(0.),
            pull: Pull::none(),
            player_pull: Pull::none(),
            swiped_open: false,
            sheet_scroll: ScrollHandle::new(),
            swipe: 0.,
            focus: cx.focus_handle(),
            noticed: None,
            shown_rev: session.read(cx).shown_rev,
            away: false,
            light_clock: None,
            _watching: watching,
        };
        this.note_notice(&session, window, cx);
        if !session.read(cx).settings.dictionary_asked {
            this.show_sheet(Sheet::Dictionary, window, cx);
        }
        this
    }

    fn lived(&mut self, phase: AppLifecyclePhase, cx: &mut Context<Self>) {
        match phase {
            AppLifecyclePhase::Background => {
                self.away = true;
                self.hub.session.update(cx, |session, _| session.went_away());
            }
            AppLifecyclePhase::Active if std::mem::take(&mut self.away) => {
                self.hub.session.update(cx, |session, cx| session.came_back(cx));
                cx.notify();
            }
            _ => {}
        }
    }

    /// Take a line of news away again after a while.
    fn note_notice(&mut self, session: &Entity<Session>, window: &mut Window, cx: &mut Context<Self>) {
        let since = session.read(cx).notice.as_ref().map(|notice| notice.since);
        if since == self.noticed {
            return;
        }
        self.noticed = since;
        let Some(since) = since else { return };
        let session = session.clone();
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(NOTICE).await;
            session.update(cx, |session, cx| {
                if session.notice.as_ref().is_some_and(|notice| notice.since == since) {
                    session.dismiss_notice(cx);
                }
            });
        })
        .detach();
    }

    /// Another source is shown: pages about what only the one before has are
    /// closed, in every tab.
    fn close_gone(&mut self, session: &Entity<Session>, cx: &App) {
        let session = session.read(cx);
        if std::mem::replace(&mut self.shown_rev, session.shown_rev) == session.shown_rev {
            return;
        }
        let before = self.opened().len();
        for pages in &mut self.pages {
            pages.retain(|opened| !is_gone(&opened.page, &session.library, |page| playlist::is_listed(session, page)));
        }
        if self.opened().len() != before {
            self.page = Slide::resting(1.);
        }
    }

    // ---- Going about ----------------------------------------------------

    fn opened(&mut self) -> &mut Vec<Opened> {
        &mut self.pages[self.tab as usize]
    }

    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.close_sheet(cx);
        self.show_playing(false, window, cx);
        window.blur(cx);
        if self.opened().last().is_some_and(|top| top.page == page) {
            return;
        }
        let hub = self.hub.clone();
        let view: AnyView = match page.clone() {
            Page::Album { artist, title } => cx.new(|cx| album::Album::new(hub, artist, title, window, cx)).into(),
            Page::Artist(name) => cx.new(|cx| artist::Artist::new(hub, name, window, cx)).into(),
            Page::Liked | Page::Playlist(_) | Page::ServerPlaylist { .. } => {
                let page = page.clone();
                cx.new(|cx| playlist::Playlist::new(hub, page, window, cx)).into()
            }
            Page::Section(section) => cx.new(|cx| section::SectionPage::new(hub, section, window, cx)).into(),
            Page::Sources => cx.new(|cx| sources::Sources::new(hub, window, cx)).into(),
            Page::AddServer => cx.new(|cx| add_server::AddServer::new(hub, window, cx)).into(),
            Page::Settings => cx.new(|cx| settings::SettingsPage::new(hub, window, cx)).into(),
            Page::Setting(group) => cx.new(|cx| settings::GroupPage::new(hub, group, cx)).into(),
            Page::Profiles => cx.new(|cx| profiles::Profiles::new(hub, window, cx)).into(),
        };
        self.opened().push(Opened { page, view });
        self.page = Slide::resting(0.);
        self.page.go(1.);
        cx.notify();
    }

    fn pick_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        if self.tab == tab {
            // Tapped again: back to where the tab begins.
            self.opened().clear();
        }
        self.tab = tab;
        self.page = Slide::resting(1.);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        if self.sheet_shown.to > 0. {
            self.close_sheet(cx);
        } else if self.playing_shown.to > 0. {
            self.show_playing(false, window, cx);
        } else {
            self.opened().pop();
            self.page = Slide::resting(1.);
        }
        cx.notify();
    }

    /// Android's Back: what is on top goes, then the tab gives way to the one
    /// the app opens on.
    /// False when there is nothing left, and the app is to leave the screen.
    fn went_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.sheet_shown.to > 0. || self.playing_shown.to > 0. || !self.opened().is_empty() {
            self.back(window, cx);
        } else {
            let first = self.hub.session.read(cx).own.opens_at();
            if self.tab == first {
                return false;
            }
            self.pick_tab(first, window, cx);
        }
        true
    }

    fn show_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        let hub = self.hub.clone();
        self.sheet_leaves = match sheet {
            Sheet::Visual => Leaves::Picture,
            Sheet::Timing => Leaves::Lyrics,
            _ => Leaves::Dark,
        };
        self.sheet = Some(match sheet {
            Sheet::Visual => cx.new(|cx| visual_sheet::VisualSheet::new(hub, cx)).into(),
            Sheet::Timing => cx.new(|cx| timing_sheet::TimingSheet::new(hub, cx)).into(),
            Sheet::Path => cx.new(|cx| path_sheet::PathSheet::new(hub, cx)).into(),
            Sheet::Tune => cx.new(|cx| tune_sheet::TuneSheet::new(hub, cx)).into(),
            Sheet::People => cx.new(|cx| along::PeopleSheet::new(hub, cx)).into(),
            sheet => cx.new(|cx| sheets::SheetView::new(hub, sheet, window, cx)).into(),
        });
        self.sheet_shown.go(1.);
        self.pull = Pull::none();
        self.sheet_scroll = ScrollHandle::new();
        cx.notify();
    }

    /// A finger pulls the sheet along where what is in the sheet can't be
    /// scrolled up any further.
    fn pull_sheet(&mut self, event: &ScrollEvent, on_it: bool, window: &mut Window, cx: &mut Context<Self>) {
        let at_top = self.sheet_scroll.offset().y > px(-1.);
        let pulled = self.pull.follow(event, on_it && at_top && self.sheet_shown.to > 0.);
        if pulled == Pulled::Nothing {
            return;
        }
        if pulled == Pulled::Closes {
            self.close_sheet(cx);
        }
        if event.touch_phase == TouchPhase::Ended {
            end_glide(event, window, cx);
        }
        // Or both would move.
        self.sheet_scroll.set_offset(Point::default());
        cx.notify();
    }

    /// The player goes down to the small one with a finger.
    fn pull_player(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let may = self.playing_shown.at > 0.9
            && self.playing_shown.to > 0.
            && self.sheet_shown.to == 0.
            && self.playing.read(cx).can_be_pulled(event.position, window);
        if event.touch_phase == TouchPhase::Ended && (std::mem::take(&mut self.swiped_open) || may) {
            end_glide(event, window, cx);
        }
        match self.player_pull.follow(event, may) {
            Pulled::Nothing => return,
            Pulled::Moved => {}
            Pulled::Closes => {
                // From where the finger left it.
                let height = f32::from(window.viewport_size().height);
                self.playing_shown = Slide::resting((1. - self.player_pull.down.at / height).clamp(0., 1.));
                self.playing_shown.to = 1.;
                self.player_pull = Pull::none();
                self.show_playing(false, window, cx);
            }
        }
        cx.notify();
    }

    fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.sheet_shown.go(0.);
        cx.notify();
    }

    fn show_playing(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == (self.playing_shown.to > 0.) {
            return;
        }
        self.playing_shown.go(if open { 1. } else { 0. });
        if self.sheet_leaves == Leaves::Lyrics {
            // It goes with the lyrics.
            self.close_sheet(cx);
        }
        self.playing.update(cx, |playing, cx| playing.set_open(open, window, cx));
        cx.notify();
    }

    fn swiped(&mut self, event: &BackGestureEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.swipe = match event.phase {
            BackGesturePhase::Started | BackGesturePhase::Progressed => event.progress.clamp(0., 1.),
            BackGesturePhase::Committed => {
                self.back(window, cx);
                0.
            }
            BackGesturePhase::Cancelled => 0.,
        };
        cx.notify();
    }

    // ---- Drawing --------------------------------------------------------

    /// The tab or the page on top of it, and while that is swiped away what
    /// is under it.
    fn draw_pages(&self, width: Pixels) -> Div {
        let pages = &self.pages[self.tab as usize];
        let under = |depth: usize| match depth {
            0 => self.tabs[self.tab as usize].clone(),
            depth => pages[depth - 1].view.clone(),
        };
        let swiping = self.swipe > 0. && self.sheet_shown.at == 0. && self.playing_shown.at == 0. && !pages.is_empty();
        let layer = |view: AnyView| div().absolute().top_0().left_0().size_full().child(view);
        let coming = 1. - self.page.at;
        let shift = if swiping { width * self.swipe } else { width * 0.2 * coming };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .when(swiping, |all| all.child(layer(under(pages.len() - 1))))
            .child(layer(under(pages.len())).left(shift).when(!swiping, |top| top.opacity(1. - coming)))
    }

    /// The small player. It floats over the page, which goes on behind it.
    fn draw_mini(&self, wide: f32, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.hub.session.read(cx);
        let track = session.current()?;
        let part = if track.secs > 0 { (session.position() / track.secs as f32).clamp(0., 1.) } else { 0. };
        let state = if session.is_going() { Lucide::Pause } else { Lucide::Play };
        let theirs = session.following();
        let led = theirs.is_some() || session.watches();
        let with = theirs.map(|theirs| (Lucide::Headphones, along::said(theirs)));
        let with = with.or_else(|| session.watches().then(|| (Lucide::Film, track.artist.clone())));
        let with = with.or_else(|| Some((Lucide::Users, session.group_name(24)?)));
        let words = match with {
            Some((sign, with)) => parts::two_lines_of(track.title.clone(), p.on_surface).child(
                h_flex()
                    .gap(px(6.))
                    .text_size(px(12.5))
                    .text_color(p.primary)
                    .child(parts::icon(sign, 13., p.primary))
                    .child(div().min_w_0().truncate().child(with)),
            ),
            None => parts::two_lines(track.title.clone(), track.artist.clone(), p.on_surface, p),
        };
        let play = if session.they_paused() || session.watches() { along::OFF } else { 1. };
        let picture = parts::cover(track.cover.as_ref(), &track.album, px(44.), px(10.));
        let shadow = BoxShadow::new(px(0.), px(4.), black().opacity(0.3)).blur_radius(px(16.));
        let (shift, strength) = self.skip.place(wide);
        let buttons = session.own.mini_buttons;
        let pushes = (session.own.mini_swipe && !led).then(|| {
            let shell = cx.entity().downgrade();
            pulled(&self.skip.aside, move |by, _, bounds, _, cx| {
                shell
                    .update(cx, |this, cx| {
                        if let Some(to) = this.skip.moved(by, f32::from(bounds.size.width)) {
                            this.hub.session.update(cx, |session, cx| session.skip(to, cx));
                        }
                        cx.notify();
                    })
                    .ok();
            })
        });
        // They still take a tap while they do nothing, or it would open the
        // player behind them.
        let skip = |id: &'static str, name: Lucide| {
            parts::icon_button(id, name, p.on_surface.opacity(if led { along::OFF } else { 1. }), p)
        };
        let mini = h_flex()
            .id("mini")
            .absolute()
            .left(MINI_GAP)
            .right(MINI_GAP)
            .bottom(MINI_GAP)
            .h(MINI)
            .px(px(8.))
            .gap(px(11.))
            .rounded(px(18.))
            .overflow_hidden()
            .bg(p.surface_container_highest)
            .shadow(vec![shadow])
            // What is behind it gets neither taps nor drags through it.
            .occlude()
            .on_click(cx.listener(|this, _, window, cx| this.show_playing(true, window, cx)))
            // Swiped up it opens too, as it closes when pulled down.
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let up = event.delta.pixel_delta(px(20.)).y < px(0.);
                if up && event.source == ScrollSource::Touch && event.touch_phase == TouchPhase::Started {
                    this.swiped_open = true;
                    this.show_playing(true, window, cx);
                }
            }))
            .child(
                h_flex()
                    .relative()
                    .left(px(shift))
                    .opacity(strength)
                    .flex_1()
                    .min_w_0()
                    .gap(px(11.))
                    .child(picture)
                    .child(words),
            )
            .children(pushes)
            .when(buttons == MiniButtons::All, |mini| {
                mini.child(skip("mini-previous", Lucide::SkipBack).on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.hub.session.update(cx, |session, cx| session.previous(cx));
                    },
                )))
            })
            .child(
                div()
                    .id("mini-play")
                    .flex_none()
                    .size(px(46.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(p.primary)
                    .opacity(play)
                    .active(move |style| style.opacity(0.8 * play))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.hub.session.update(cx, |session, cx| session.toggle(cx));
                    }))
                    .child(parts::icon(state, 22., p.on_primary)),
            )
            .when(buttons != MiniButtons::Play, |mini| {
                mini.child(skip("mini-next", Lucide::SkipForward).on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.hub.session.update(cx, |session, cx| session.next(cx));
                    },
                )))
            })
            .child(
                div()
                    .absolute()
                    .left(px(14.))
                    .right(px(14.))
                    .bottom_0()
                    .h(px(2.5))
                    .rounded_full()
                    .bg(p.outline_variant)
                    .child(div().h_full().w(relative(part)).rounded_full().bg(p.primary)),
            );
        Some(mini.into_any_element())
    }

    /// The tabs along the bottom.
    fn draw_dock(&self, bottom: Pixels, p: Palette, cx: &mut Context<Self>) -> Div {
        let own = &self.hub.session.read(cx).own;
        let shown = TABS.iter().filter(|(tab, ..)| own.shows_tab(*tab));
        let tabs = shown.map(|&(tab, name, picture)| {
            let on = self.tab == tab;
            let colour = if on { p.on_surface } else { p.on_surface_variant };
            v_flex()
                .id(name)
                .flex_1()
                .items_center()
                .gap(px(3.))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colour)
                .on_click(cx.listener(move |this, _, window, cx| this.pick_tab(tab, window, cx)))
                .child(
                    div()
                        .w(px(56.))
                        .h(px(30.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |pill| pill.bg(p.secondary_container))
                        .child(parts::icon(picture, 21., if on { p.on_secondary_container } else { colour })),
                )
                .child(name)
        });
        let tabs: Vec<_> = tabs.collect();
        v_flex()
            .flex_none()
            .w_full()
            .pt(px(4.))
            .pb(parts::above_line(bottom, true))
            .bg(p.surface_container)
            .child(h_flex().w_full().h(px(58.)).items_start().pt(px(4.)).children(tabs))
    }

    fn draw_sheet(&self, size: Size<Pixels>, bottom: Pixels, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        self.hub.over.height.set(px(0.));
        self.hub.over.timing.set(false);
        let view = self.sheet.clone()?;
        let shown = self.sheet_shown.at * (1. - self.swipe * 0.4);
        let down = self.pull.down.at;
        let leaves = self.sheet_leaves;
        let clear = leaves != Leaves::Dark;
        // Of one height whatever it shows, or the picture over it would jump.
        let tall = if leaves == Leaves::Lyrics { timing_sheet::HIGH } else { size.height * 0.46 } + bottom;
        match leaves {
            Leaves::Dark => {}
            Leaves::Picture => self.hub.over.height.set((tall - size.height * 0.5 * (1. - shown) - px(down)).max(px(0.))),
            // The lines are laid out once for it, and not all the way along.
            Leaves::Lyrics if self.sheet_shown.to > 0. => {
                self.hub.over.height.set(tall);
                self.hub.over.timing.set(true);
            }
            Leaves::Lyrics => {}
        }
        let dim = if clear { 0. } else { 0.6 * shown * (1. - down / f32::from(size.height)).max(0.) };
        let panel = v_flex()
            .id("sheet")
            .absolute()
            .left_0()
            .right_0()
            .bottom(-size.height * 0.5 * (1. - shown) - px(down))
            .max_h(size.height * 0.86)
            .when(clear, |panel| panel.h(tall))
            .pb(bottom.max(px(12.)))
            .rounded_t(px(28.))
            // In the black theme that is the page's own black, and the sheet
            // would have no edge.
            .bg(if p.surface_container == p.surface { p.surface_container_high } else { p.surface_container })
            .opacity(shown.min(1.))
            // Taps on it stay with it.
            .occlude()
            .child(pull::listen(cx.entity().downgrade(), |this, event, on_it, window, cx| {
                this.pull_sheet(event, on_it, window, cx)
            }))
            .child(
                div().w_full().h(px(22.)).flex_none().flex().items_center().justify_center().child(
                    div().w(px(34.)).h(px(4.)).rounded_full().bg(p.outline),
                ),
            )
            .child(
                div()
                    .id("sheet-body")
                    .w_full()
                    .min_h_0()
                    .when(clear, |body| body.flex_1())
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.sheet_scroll)
                    .child(match clear {
                        // The picture over it is drawn anew all the time, and this need not be.
                        true => view.cached(StyleRefinement::default().size_full()).into_any_element(),
                        false => view.into_any_element(),
                    }),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .when(leaves != Leaves::Lyrics, |all| all.child(
                    div()
                        .id("scrim")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .bg(black().opacity(dim))
                        .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
                ))
                .child(panel),
        )
    }

    fn draw_notice(&self, above: Pixels, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let notice = self.hub.session.read(cx).notice.clone()?;
        Some(
            div().absolute().left(px(12.)).right(px(12.)).bottom(above).child(
                div()
                    .id("notice")
                    .w_full()
                    .px_4()
                    .py_3()
                    .rounded(px(14.))
                    .bg(p.on_surface)
                    .text_color(p.surface)
                    .text_size(px(13.5))
                    .line_height(relative(1.35))
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hub.session.update(cx, |session, cx| session.dismiss_notice(cx));
                    }))
                    .child(notice.text),
            ),
        )
    }

    fn match_clock(&mut self, cx: &App) {
        let shows_playing = self.playing_shown.at > 0.5;
        let light = cx.theme().is_dark() || (shows_playing && self.playing.read(cx).is_dark());
        if self.light_clock.replace(light) != Some(light) {
            phone::light_clock(light);
        }
    }
}

/// Whether nothing is left of what a page is about, now that another source is
/// shown. `listed`: whether a playlist is among those shown.
fn is_gone(page: &Page, library: &Library, listed: impl FnOnce(&Page) -> bool) -> bool {
    match page {
        Page::Album { artist, title } => album::find(library, artist, title).is_none(),
        Page::Artist(name) => artist::find(library, name).is_none(),
        Page::Playlist(_) | Page::ServerPlaylist { .. } => !listed(page),
        _ => false,
    }
}

/// Nothing glides on after a finger that moved a whole sheet or the player.
/// Going on unseen, the glide would take the next tap.
fn end_glide(event: &ScrollEvent, window: &mut Window, cx: &mut App) {
    let position = event.position;
    window.defer(cx, move |window, cx| lists::stop_gliding(position, window, cx));
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.covers.update(cx, |covers, _| covers.redrawn());
        let mut moving = material::animate(cx);
        for slide in [&mut self.page, &mut self.playing_shown, &mut self.sheet_shown, &mut self.pull.down, &mut self.player_pull.down] {
            moving |= slide.step();
        }
        moving |= self.skip.step();
        if self.sheet_shown.at == 0. && self.sheet_shown.to == 0. && self.sheet.take().is_some() {
            // Or the keyboard of a field in it would stay.
            window.blur(cx);
        }
        if moving {
            window.request_animation_frame();
        }
        self.match_clock(cx);

        let p = cx.m3();
        let (insets, keyboard) = (parts::insets(window), parts::keyboard(window));
        let size = window.viewport_size();
        let typing = keyboard > px(0.);
        // Nothing under the player is drawn once it covers everything.
        let playing = self.playing_shown.at * if self.sheet.is_none() { 1. - self.swipe * 0.3 } else { 1. };
        let playing = (playing - self.player_pull.down.at / f32::from(size.height)).max(0.);
        let covered = playing >= 1.;
        let notice_above = if covered || typing { keyboard.max(insets.bottom) + px(16.) } else { insets.bottom + px(140.) };

        div()
            .image_cache(self.covers.clone())
            .id("shell")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(p.surface)
            .font_family(TEXT_FONT)
            .text_size(px(14.))
            .text_color(p.on_surface)
            .track_focus(&self.focus)
            .on_back_gesture(cx.listener(Self::swiped))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // For a computer, which has no edge to swipe from.
                if event.keystroke.key == "escape" {
                    this.back(window, cx);
                }
            }))
            .when(!covered, |all| {
                all.child(
                    v_flex()
                        .size_full()
                        .pt(insets.top)
                        .when(typing, |page| page.pb(keyboard))
                        .child(self.draw_pages(size.width).when(!typing, |pages| pages.children(self.draw_mini(f32::from(size.width), p, cx))))
                        .when(!typing, |page| page.child(self.draw_dock(insets.bottom, p, cx))),
                )
            })
            .when(playing > 0., |all| {
                all.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(size.height * (1. - playing))
                        .size_full()
                        .occlude()
                        .bg(p.surface)
                        .child(pull::listen(cx.entity().downgrade(), |this, event, _, window, cx| {
                            this.pull_player(event, window, cx)
                        }))
                        .child(self.playing.clone()),
                )
            })
            .children(self.draw_sheet(size, insets.bottom.max(keyboard), p, cx))
            .children(self.draw_notice(notice_above, p, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, is_gone};
    use symphh_engine::library::{Library, Track};

    #[test]
    fn pages_go_with_what_they_are_about() {
        let song = |artist: &str, album: &str| -> Track {
            serde_json::from_value(serde_json::json!({
                "source_id": "s", "locator": {"Subsonic": album},
                "title": "t", "artist": artist, "album": album, "album_artist": artist,
                "disc": 1, "number": 1, "secs": 200, "added": 0, "cover": null, "cover_id": null,
            }))
            .unwrap()
        };
        let library = Library::build(vec![song("Aru", "Harbour")]);
        let gone = |page: Page, listed: bool| is_gone(&page, &library, |_| listed);
        let album = |artist: &str, title: &str| Page::Album { artist: artist.into(), title: title.into() };
        assert!(!gone(album("aru", "Harbour"), false), "the other source has it too");
        assert!(gone(album("Aru", "Night"), true) && gone(album("Bee", "Harbour"), true));
        assert!(!gone(Page::Artist("Aru".into()), false));
        assert!(gone(Page::Artist("Bee".into()), true));
        let server = || Page::ServerPlaylist { source: "s".into(), id: "1".into() };
        assert!(gone(server(), false) && !gone(server(), true));
        assert!(gone(Page::Playlist("p".into()), false) && !gone(Page::Playlist("p".into()), true));
        for stays in [Page::Liked, Page::Sources, Page::AddServer, Page::Settings] {
            assert!(!gone(stays.clone(), false), "{stays:?}");
        }
    }
}

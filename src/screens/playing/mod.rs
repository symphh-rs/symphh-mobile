//! What is playing, over the whole screen: Player, Lyrics, Queue and
//! Visualiser, with a switcher between them at the bottom.
//!
//! The shell slides all of it in and out. While it is there it is drawn anew
//! with each frame of the music, so nothing here is worked out twice: lines,
//! colours and pictures are kept until the song or a setting changes.

mod controls;
mod lyrics;
mod player;
mod queue;
mod visual;

use std::time::Instant;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::ColorStyle;

use self::lyrics::{LyricsPane, TOLD};
use self::queue::QueuePane;
use self::visual::VisualPane;
use super::Hub;
use crate::look::material::{Material as _, Palette, theme_colours};
use crate::look::parts;
use crate::look::seek::Tide;
use crate::look::skip::Skip;
use crate::look::touch::Grasp;
use crate::phone;
use crate::session::{Lyrics, OpensOn, Own, Session};

/// How lively colours flow while nobody listens to the sound itself.
const QUIET_ENERGY: f32 = 0.33;
/// The switcher with the room over it. Under it is what the phone keeps for
/// itself, or this much where that is nothing.
const FOOT: Pixels = px(54.);
/// The row at the top, with the arrow and the three dots.
const HEAD: Pixels = px(52.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    Player,
    Lyrics,
    Queue,
    Visual,
}

impl Shows {
    const ALL: [(Self, &'static str, Lucide); 4] = [
        (Self::Player, "Player", Lucide::Disc3),
        (Self::Lyrics, "Lyrics", Lucide::TextQuote),
        (Self::Queue, "Queue", Lucide::ListMusic),
        (Self::Visual, "Visualiser", Lucide::AudioLines),
    ];

    /// The page that is meant in the settings. Nothing for whatever page it
    /// was the last time.
    fn of(side: OpensOn) -> Option<Self> {
        match side {
            OpensOn::Last => None,
            OpensOn::Player => Some(Self::Player),
            OpensOn::Lyrics => Some(Self::Lyrics),
            OpensOn::Queue => Some(Self::Queue),
            OpensOn::Visualiser => Some(Self::Visual),
        }
    }

    fn side(self) -> OpensOn {
        match self {
            Self::Player => OpensOn::Player,
            Self::Lyrics => OpensOn::Lyrics,
            Self::Queue => OpensOn::Queue,
            Self::Visual => OpensOn::Visualiser,
        }
    }

    /// What was the last page when the app is started.
    fn at_start(own: &Own) -> Self {
        own.keeps_side.then_some(own.last_side).and_then(Self::of).unwrap_or(Self::Player)
    }
}

pub struct NowPlaying {
    hub: Hub,
    shows: Shows,
    open: bool,
    /// The app is not in front.
    away: bool,
    /// The screen was asked to stay on.
    awake: bool,
    /// The song this last knew of.
    song_no: u64,
    /// When this was made, for what comes and goes by the clock.
    started: Instant,
    tide: Tide,
    /// Where a finger holds the seek bar, 0..=1.
    scrub: Option<f32>,
    seek_grasp: Grasp,
    /// Who holds Previous, and who Next.
    skip_grasps: [Grasp; 2],
    /// The cover pushed sideways, to another song.
    skip: Skip,
    /// When the cover was tapped last, and when two taps liked the song.
    tapped: Option<Instant>,
    liked: Option<Instant>,
    /// When taps on the cover jumped within the song, and how far together.
    jumped: Option<(Instant, i32)>,
    lyrics: LyricsPane,
    queue: QueuePane,
    visual: VisualPane,
    /// Has the header of the lyrics drawn once more when its news is old.
    telling: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl NowPlaying {
    pub fn new(hub: Hub, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let heard = cx.observe_in(&hub.session, window, |this, _, window, cx| this.heard(window, cx));
        let view = cx.entity().downgrade();
        let handle = window.window_handle();
        let moved = cx.on_app_lifecycle(move |phase, cx| {
            let away = !matches!(phase, AppLifecyclePhase::Active | AppLifecyclePhase::Inactive | AppLifecyclePhase::Foreground);
            let tell = |_: AnyView, window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| {
                    this.away = away;
                    if away {
                        this.let_go(cx);
                    }
                    this.settle(window, cx);
                })
                .ok();
            };
            handle.update(cx, tell).ok();
        });
        let shows = Shows::at_start(&hub.session.read(cx).own);
        Self {
            hub,
            shows,
            open: false,
            away: false,
            awake: false,
            song_no: 0,
            started: Instant::now(),
            tide: Tide::new(),
            scrub: None,
            seek_grasp: Grasp::default(),
            skip_grasps: Default::default(),
            skip: Skip::new(),
            tapped: None,
            liked: None,
            jumped: None,
            lyrics: LyricsPane::new(),
            queue: QueuePane::new(),
            visual: VisualPane::new(),
            telling: None,
            _heard: [heard, moved],
        }
    }

    /// It comes up over the other screens, or is put away.
    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = open;
        if open {
            self.shows = Shows::of(self.hub.session.read(cx).own.opens_on).unwrap_or(self.shows);
            self.turned_to(cx);
        } else {
            self.let_go(cx);
        }
        self.settle(window, cx);
    }

    /// Whether what shows at the top is dark whatever the theme is, so that
    /// the phone's clock over it has to be light.
    pub fn is_dark(&self) -> bool {
        self.shows == Shows::Visual
    }

    fn show(&mut self, shows: Shows, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows == shows {
            return;
        }
        self.shows = shows;
        self.let_go(cx);
        self.turned_to(cx);
        self.settle(window, cx);
    }

    /// One of the four comes to be seen.
    fn turned_to(&mut self, cx: &mut Context<Self>) {
        let side = self.shows.side();
        self.hub.session.update(cx, |session, cx| session.note_side(side, cx));
        let session = self.hub.session.read(cx);
        self.queue.heard(session);
        match self.shows {
            Shows::Player => {}
            Shows::Lyrics => self.lyrics.opened(),
            Shows::Queue => self.queue.opened(session),
            Shows::Visual => self.visual.opened(),
        }
        cx.notify();
    }

    /// What a finger still does on the seek bar or a button counts no more.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.scrub = None;
        self.seek_grasp.let_go();
        self.skip_grasps.iter().for_each(Grasp::let_go);
        self.hub.session.update(cx, |session, cx| session.unwind(cx));
    }

    /// The session changed.
    fn heard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.hub.session.read(cx);
        if self.song_no != session.song_no {
            self.song_no = session.song_no;
            // A finger on the bar held a place in the song before.
            self.let_go(cx);
        }
        let session = self.hub.session.read(cx);
        self.queue.heard(session);
        if self.lyrics.heard(session) {
            self.telling = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TOLD).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
        if self.open && self.hub.session.read(cx).queue.is_empty() {
            // Not at once: the shell may be what changed the queue.
            let hub = self.hub.clone();
            window.defer(cx, move |window, cx| hub.now_playing(false, window, cx));
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// Ask for what the page in view needs, and stop asking for what no page
    /// does.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = self.open && !self.away;
        let session = self.hub.session.read(cx);
        let words = match self.shows {
            Shows::Lyrics => true,
            Shows::Visual => session.settings.visual_lyrics,
            Shows::Player | Shows::Queue => false,
        };
        if self.open && words && matches!(session.lyrics, Lyrics::Unloaded) {
            self.hub.session.update(cx, |session, cx| session.want_lyrics(cx));
        }
        if seen && self.shows == Shows::Visual {
            self.renew_backdrop(window, cx);
        }
        let session = self.hub.session.read(cx);
        session.watch_sound(seen && self.shows == Shows::Visual);
        let awake = seen && session.playing && self.is_watched(session);
        if self.awake != awake {
            self.awake = awake;
            phone::keep_awake(awake);
        }
    }

    /// Whether the page in view is one to look at without touching it.
    fn is_watched(&self, session: &Session) -> bool {
        match self.shows {
            Shows::Player | Shows::Queue => false,
            Shows::Lyrics => session.own.lyrics_awake && (session.lyrics_timed() || session.lyrics_roll()),
            Shows::Visual => session.own.visual_awake,
        }
    }

    /// Whether a finger that came down here pulls the player down. Where there
    /// is a list, that is the header over it.
    pub fn can_be_pulled(&self, at: Point<Pixels>, window: &Window) -> bool {
        match self.shows {
            Shows::Player | Shows::Visual => true,
            Shows::Lyrics | Shows::Queue => at.y < parts::insets(window).top + HEAD,
        }
    }

    fn draw_switcher(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        parts::track(p).children(Shows::ALL.map(|(shows, name, icon)| {
            let on = self.shows == shows;
            let colour = if on { p.on_primary } else { p.on_surface_variant };
            parts::segment(name, on, p)
                .flex_1()
                .when(on, |pill| pill.flex_grow(2.1).child(parts::icon(icon, 18., colour)).child(name))
                .when(!on, |pill| pill.child(parts::icon(icon, 18., colour)))
                .on_click(cx.listener(move |this, _, window, cx| this.show(shows, window, cx)))
        }))
    }
}

impl Render for NowPlaying {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.m3();
        let dark = cx.theme().is_dark();
        let visual = self.shows == Shows::Visual;
        let session = self.hub.session.read(cx);
        let playing = session.playing;
        // Mono means no colour at all, so there the theme's grey is used.
        let mono = session.settings.color_style == ColorStyle::Mono;
        let colours = match session.cover_colours.is_empty() || mono {
            true => theme_colours(theme.primary),
            false => session.cover_colours.clone(),
        };
        let energy = if visual { self.visual.energy() } else { QUIET_ENERGY };
        // The visualiser takes its colours from here too, and has a switch of
        // its own for them.
        let (waves, flows) = (session.settings.wavy_seek, session.settings.animate_progress || visual);
        let seconds = self.tide.step(playing, energy, waves, flows, colours, dark || visual);
        let mut moving = playing || self.tide.restless();
        moving |= self.skip.step() || self.liked.is_some_and(|since| since.elapsed() < player::LIKED);
        moving |= self.jumped.is_some_and(|(since, _)| since.elapsed() < player::LIKED);
        if visual {
            moving |= self.visual.step(session, &self.hub.over, seconds);
            self.visual.tidy(window, cx);
        }
        // Away, the phone draws nothing anyway.
        if moving {
            window.request_animation_frame();
        }

        let screen = window.viewport_size();
        let insets = parts::insets(window);
        let foot = FOOT + parts::above_line(insets.bottom, false);
        let mut room = size(screen.width, screen.height - insets.top - foot);
        if self.hub.over.timing.get() {
            // The lines keep to what the sheet leaves of the page.
            room.height = room.height.min(screen.height - insets.top - self.hub.over.height.get()).max(px(120.));
        }
        let p = if visual { self.colours_on_backdrop(theme, dark, cx) } else { theme };
        let body = match self.shows {
            Shows::Player => self.draw_player(room, p, window, cx).into_any_element(),
            Shows::Lyrics => self.draw_lyrics(seconds, screen.width, p, window, cx).into_any_element(),
            Shows::Queue => self.draw_queue(seconds, screen.width, p, window, cx).into_any_element(),
            Shows::Visual => self.draw_visual(p, window, cx).into_any_element(),
        };
        let shows = if visual { self.visual.buttons() } else { 1. };
        let switcher = (shows > 0.01).then(|| {
            // Whatever is between it and the edge is not for the ring's tap.
            h_flex()
                .absolute()
                .left_0()
                .bottom_0()
                .w_full()
                .h(foot)
                .px(parts::SIDE)
                .pt(FOOT - parts::TOUCH)
                .items_start()
                .occlude()
                .opacity(shows)
                .child(self.draw_switcher(p, cx))
        });
        div()
            .relative()
            .size_full()
            .text_color(p.on_surface)
            .map(|all| match visual {
                true => all.child(body),
                false => all.child(div().absolute().top(insets.top).left_0().w_full().h(room.height).child(body)),
            })
            .children(switcher)
    }
}

#[cfg(test)]
mod tests {
    use super::{OpensOn, Own, Shows};

    #[test]
    fn the_last_page_is_the_first_after_a_restart_only_where_it_is_kept() {
        let own = Own { last_side: OpensOn::Lyrics, ..Own::default() };
        assert_eq!(Shows::at_start(&own), Shows::Player);
        let kept = Own { keeps_side: true, ..own };
        assert_eq!(Shows::at_start(&kept), Shows::Lyrics);
        assert_eq!(Shows::at_start(&Own { last_side: OpensOn::Last, ..kept }), Shows::Player, "that is no page");
        assert!(Shows::ALL.iter().all(|(shows, ..)| Shows::of(shows.side()) == Some(*shows)));
    }
}

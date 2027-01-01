//! Now playing: Lyrics. Timed lines follow the song, the sung one in the
//! middle; ones without times are read by scrolling, or roll along.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{LyricsChoice, LyricsSize};
use symphh_engine::library::{current_lyric, lyric_move};
use symphh_engine::romanize::Ruby;

use super::NowPlaying;
use super::controls::lit;
use crate::look::material::Palette;
use crate::look::parts;
use crate::look::seek::settled;
use crate::screens::{Hub, Sheet, timing_sheet};
use crate::session::{Lyrics, Session, Translation};

/// The size of the words, of the furigana over them, of the reading in Latin
/// letters under them, and of the translation.
pub const WORDS: f32 = 23.;
const FURIGANA: f32 = 10.5;
const LATIN: f32 = 13.5;
const ENGLISH: f32 = 14.5;
/// Room at the sides of the lines.
pub const SIDE: f32 = 22.;
/// A finger that the system takes away is not told of. So one that has been on
/// the lines for longer than this is taken to be gone.
const FINGER: Duration = Duration::from_secs(30);
/// How long the header says what came of a translation.
pub const TOLD: Duration = Duration::from_secs(6);

/// A piece of Japanese with the reading that goes over it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    text: SharedString,
    reading: Option<SharedString>,
}

/// A line of lyrics, ready to draw.
pub(super) struct Line {
    pub at: Option<f32>,
    pub text: SharedString,
    /// With furigana: the parts that a row can end between.
    pub ruby: Option<Vec<Vec<Piece>>>,
    pub reading: Option<SharedString>,
    pub english: Option<SharedString>,
}

/// What the lines were made of. Another one, and they are made again.
#[derive(Clone, Copy, PartialEq)]
struct Made {
    song: u64,
    rev: u64,
    furigana: bool,
    readings: bool,
    english: bool,
    size: f32,
    width: Pixels,
    /// Room over the first line, and under the last, so that the sung one is
    /// in the middle from the first to the last. Nothing where no line is sung.
    room: Pixels,
    lacks: bool,
}

pub struct LyricsPane {
    list: ListState,
    lines: Rc<Vec<Line>>,
    made: Option<Made>,
    /// It has yet to go anywhere, and goes there without gliding.
    at_once: bool,
    /// The line it last went to, or the top. `None`: it has yet to go.
    line: Option<Option<usize>>,
    /// Where it is gliding to, in points from the top.
    target: Option<f32>,
    /// When a finger last scrolled it. It stays there for a while.
    held: Rc<Cell<Option<Instant>>>,
    /// Since when a finger is on lines that roll.
    finger: Rc<Cell<Option<Instant>>>,
    translation: Translation,
    told: Option<Instant>,
}

impl LyricsPane {
    pub fn new() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(200.)).measure_all();
        let held = Rc::new(Cell::new(None));
        list.set_scroll_handler({
            let held = held.clone();
            move |_, _, _| held.set(Some(Instant::now()))
        });
        Self {
            list,
            lines: Rc::default(),
            made: None,
            at_once: true,
            line: None,
            target: None,
            held,
            finger: Rc::default(),
            translation: Translation::None,
            told: None,
        }
    }

    /// Go to the sung line at once when it is next drawn.
    pub fn opened(&mut self) {
        self.held.set(None);
        self.finger.set(None);
        self.at_once = true;
        self.line = None;
        self.target = None;
    }

    /// The session changed. True when the header has something to tell, which
    /// it has to stop telling after `TOLD`.
    pub fn heard(&mut self, session: &Session) -> bool {
        let news = self.translation != session.translation;
        self.translation = session.translation;
        if news {
            let over = !matches!(self.translation, Translation::None | Translation::Working);
            self.told = over.then(Instant::now);
        }
        news && self.told.is_some()
    }

    /// Have the lines as the session has them now.
    pub(super) fn renew(&mut self, session: &Session, width: Pixels) {
        let Lyrics::Ready(lines) = &session.lyrics else { return };
        let made = Made {
            song: session.song_no,
            rev: session.lyrics_rev,
            furigana: session.settings.furigana,
            readings: session.settings.romanize_lyrics,
            english: session.show_english,
            size: size_of(session.settings.lyrics_size),
            width,
            room: match lines.iter().any(|line| line.at.is_some()) {
                true => self.list.viewport_bounds().size.height / 2.,
                false => px(0.),
            },
            lacks: session.lacks_dictionary(),
        };
        if self.made == Some(made) {
            return;
        }
        // Larger letters are as if the page were narrower.
        let room = (f32::from(width) - SIDE * 2.) * WORDS / made.size;
        let extra = |list: &[Option<String>], n: usize, on: bool| {
            list.get(n).cloned().flatten().filter(|text| on && !text.trim().is_empty()).map(SharedString::from)
        };
        let ready = |(n, line): (usize, &symphh_engine::library::LyricLine)| Line {
            at: line.at,
            text: line.text.clone().into(),
            ruby: session.ruby.get(n).filter(|_| made.furigana).cloned().flatten().map(|pieces| breakable(pieces, room)),
            reading: extra(&session.readings, n, made.readings),
            english: extra(&session.english, n, made.english),
        };
        self.lines = Rc::new(lines.iter().enumerate().map(ready).collect());
        // The same lines, only taller or less so: it stays where it is.
        let same = self.made.is_some_and(|before| before.song == made.song) && self.list.item_count() == lines.len() + 2;
        self.made = Some(made);
        if same {
            self.list.remeasure();
        } else {
            // One more at each end, for the room there.
            self.list.reset(lines.len() + 2);
            self.at_once = true;
        }
        self.line = None;
        self.target = None;
    }

    pub(super) fn lines(&self) -> Rc<Vec<Line>> {
        self.lines.clone()
    }

    /// Keep the sung line in the middle, gliding to it. True while there is
    /// still some way to go.
    fn follow(&mut self, session: &Session, seconds: f32) -> bool {
        let Lyrics::Ready(lines) = &session.lyrics else { return false };
        if let Some(since) = self.held.get() {
            self.target = None;
            let hold = Duration::from_secs(session.own.lyrics_hold.into());
            // While the music rests there is nothing to go back to, and
            // whoever reads on is left alone.
            if since.elapsed() < hold || !session.playing {
                return false;
            }
            self.held.set(None);
            self.line = None;
        }
        if session.lyrics_roll() {
            return self.roll(rolled(session.position(), session.length()), seconds);
        }
        let mut waits = false;
        match lyric_move(lines, session.lyric_position(), self.line) {
            None => {}
            // Before the first line is sung, that one waits in the middle.
            Some(line) => match place_of(&self.list, line.unwrap_or(0) + 1) {
                Some((top, height)) => {
                    let room = f32::from(self.list.viewport_bounds().size.height);
                    let most = f32::from(self.list.max_offset_for_scrollbar().y);
                    self.target = Some((top + height / 2. - room / 2.).clamp(0., most));
                    self.line = Some(line);
                }
                // Not laid out yet: the next frame knows.
                None => waits = true,
            },
        }
        let Some(target) = self.target else { return waits };
        let at = -f32::from(self.list.scroll_px_offset_for_scrollbar().y);
        let next = if std::mem::take(&mut self.at_once) { target } else { settled(at, target, seconds, 7.) };
        if next < 0.5 {
            // Lines that are not laid out yet have no height, and nothing far
            // down a list without any is taken for its end.
            self.list.scroll_to(ListOffset::default());
        } else {
            self.list.set_offset_from_scrollbar(point(px(0.), px(-next)));
        }
        if (next - target).abs() < 0.25 {
            self.target = None;
        }
        self.target.is_some()
    }

    /// Lines without times go by as the song does. `share` is how much of them
    /// has. True while they are still on their way there.
    fn roll(&mut self, share: f32, seconds: f32) -> bool {
        if self.finger.get().is_some_and(|since| since.elapsed() < FINGER) {
            return false;
        }
        if self.at_once && place_of(&self.list, 1).is_none() {
            // Not laid out yet: the next frame knows how long they are.
            return true;
        }
        let target = f32::from(self.list.max_offset_for_scrollbar().y) * share;
        let at = -f32::from(self.list.scroll_px_offset_for_scrollbar().y);
        let close = (target - at).abs() < 0.25;
        let next = if std::mem::take(&mut self.at_once) || close { target } else { settled(at, target, seconds, 4.) };
        if next != at {
            self.list.set_offset_from_scrollbar(point(px(0.), px(-next)));
        }
        next != target
    }
}

/// How much of lyrics without times has gone by. Hardly anyone sings in a
/// song's first eighth or its last: they are at their top in the one, and at
/// their end in the other.
fn rolled(at: f32, length: f32) -> f32 {
    const ENDS: f32 = 1. / 8.;
    if length <= 0. {
        return 0.;
    }
    ((at / length - ENDS) / (1. - ENDS * 2.)).clamp(0., 1.)
}

/// To lay under lines that roll. They stop while a finger is on them, or the
/// mouse's button is down, and count from when it lets go.
fn fingers(finger: &Rc<Cell<Option<Instant>>>, held: &Rc<Cell<Option<Instant>>>) -> impl IntoElement {
    let (finger, held) = (finger.clone(), held.clone());
    let listen = move |_: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, _: &mut App| {
        let down = {
            let finger = finger.clone();
            move |phase: DispatchPhase, window: &Window| {
                if phase.capture() && hitbox.is_hovered(window) {
                    finger.set(Some(Instant::now()));
                }
            }
        };
        let up = move |phase: DispatchPhase| {
            if phase.capture() && finger.take().is_some() {
                held.set(Some(Instant::now()));
            }
        };
        window.on_mouse_event({
            let down = down.clone();
            move |event: &TouchDragEvent, phase, window, _| {
                if event.phase == TouchPhase::Started {
                    down(phase, window);
                }
            }
        });
        window.on_mouse_event(move |_: &MouseDownEvent, phase, window, _| down(phase, window));
        // It lets go of them as a tap or at the end of a scroll.
        window.on_mouse_event({
            let up = up.clone();
            move |_: &MouseUpEvent, phase, _, _| up(phase)
        });
        window.on_mouse_event(move |event: &ScrollEvent, phase, _, _| {
            if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                up(phase);
            }
        });
    };
    canvas(|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal), listen)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// How far down the item `n` begins and how high it is, in points. Nothing
/// before the lines have been laid out.
fn place_of(list: &ListState, n: usize) -> Option<(f32, f32)> {
    // A list tells only of what is on the screen or below. So it is sent
    // there and back again, before anything is drawn.
    let was = list.logical_scroll_top();
    list.scroll_to(ListOffset { item_ix: n, offset_in_item: px(0.) });
    let top = -f32::from(list.scroll_px_offset_for_scrollbar().y);
    let height = list.bounds_for_item(n).map(|bounds| f32::from(bounds.size.height));
    list.scroll_to(was);
    Some((top, height.filter(|height| *height > 0.)?))
}

/// The pieces of a Japanese line, put into parts that a row can end between.
/// A line that fits into `room` keeps the pieces it came in.
fn breakable(pieces: Vec<Ruby>, room: f32) -> Vec<Vec<Piece>> {
    let whole = |piece: Ruby| Piece { text: piece.text.into(), reading: piece.reading.map(Into::into) };
    if pieces.iter().map(width_of).sum::<f32>() < room * 0.96 {
        return pieces.into_iter().map(|piece| vec![whole(piece)]).collect();
    }
    /// Longer than this, a word is broken like anything else.
    const LONGEST: usize = 12;
    let mut parts: Vec<Vec<Piece>> = Vec::new();
    // Whether what comes next has to stay with what is already there.
    let mut opened = false;
    for piece in pieces {
        if piece.reading.is_some() && piece.text.chars().count() <= LONGEST && width_of(&piece) < room {
            match parts.last_mut().filter(|_| opened) {
                Some(part) => part.push(whole(piece)),
                None => parts.push(vec![whole(piece)]),
            }
            opened = false;
            continue;
        }
        let mut word = String::new();
        let mut chars = piece.text.chars().peekable();
        while let Some(c) = chars.next() {
            word.push(c);
            // Letters go on until the word is over, with the space after it.
            let goes_on = |next: &char| {
                (is_letter(c) && (is_letter(*next) || next.is_whitespace()) && word.chars().count() < LONGEST)
                    || clings(*next)
                    || opens(c)
            };
            if chars.peek().is_some_and(goes_on) {
                continue;
            }
            let bit = Piece { text: std::mem::take(&mut word).into(), reading: None };
            let stays = opened || bit.text.chars().next().is_some_and(clings);
            opened = opens(c);
            match parts.last_mut().filter(|_| stays) {
                Some(part) => part.push(bit),
                None => parts.push(vec![bit]),
            }
        }
    }
    parts
}

/// About how wide a piece is drawn: kana and kanji are as wide as they are
/// high, other letters narrower.
fn width_of(piece: &Ruby) -> f32 {
    wide(&piece.text, piece.reading.as_deref())
}

fn wide(text: &str, reading: Option<&str>) -> f32 {
    let wide = |text: &str, size: f32| text.chars().map(|c| if c < '\u{1100}' { size * 0.62 } else { size }).sum::<f32>();
    wide(text, WORDS).max(reading.map_or(0., |reading| wide(reading, FURIGANA)))
}

fn is_letter(c: char) -> bool {
    c < '\u{1100}' && !c.is_whitespace()
}

/// Marks and small kana that no row begins with.
fn clings(c: char) -> bool {
    "、。，．！？!?,.・…ー〜）」』】〉》〕］)]ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ々".contains(c)
}

/// Brackets that no row ends with.
fn opens(c: char) -> bool {
    "（「『【〈《〔［([".contains(c)
}

/// What the header says of a translation, if anything.
fn news_of(translation: Translation) -> Option<&'static str> {
    match translation {
        Translation::None => None,
        Translation::Working => Some("Looking for English"),
        Translation::Done => Some("Translated by MyMemory"),
        Translation::FromLyrics => Some("English lyrics from LRCLIB"),
        Translation::CutShort => Some("Partly translated, more tomorrow"),
        Translation::Failed => Some("No English found"),
    }
}

/// Japanese with its furigana, in letters of `size`. Rows end only between
/// parts, so that a long line never runs out of the screen and no reading is
/// torn off its kanji.
pub(super) fn ruby_line(parts: &[Vec<Piece>], size: f32) -> Div {
    let small = px(FURIGANA * size / WORDS);
    let over = small * 1.25;
    let piece = |piece: &Piece| {
        v_flex()
            .flex_none()
            .child(match &piece.reading {
                Some(reading) => div()
                    .w_full()
                    .h(over)
                    .text_center()
                    .text_size(small)
                    .line_height(over)
                    .font_weight(FontWeight::NORMAL)
                    .whitespace_nowrap()
                    .child(reading.clone()),
                // Keeps the pieces level with each other.
                None => div().h(over),
            })
            .child(div().w_full().text_center().whitespace_nowrap().child(piece.text.clone()))
    };
    h_flex()
        .w_full()
        .flex_wrap()
        .items_end()
        .text_size(px(size))
        .line_height(px(size * 1.25))
        .children(parts.iter().map(|part| h_flex().flex_none().items_end().children(part.iter().map(piece))))
}

impl Line {
    /// The size its words have to have to go into two rows `room` wide.
    pub(super) fn size_for_two(&self, room: f32) -> f32 {
        const SMALLEST: f32 = 15.;
        let wide = match &self.ruby {
            Some(parts) => parts.iter().flatten().map(|piece| wide(&piece.text, piece.reading.as_deref())).sum(),
            None => wide(&self.text, None),
        };
        // Rows end before the edge, where a word does not fit any more.
        let rows = wide / (room * 0.9);
        if rows > 2. { (WORDS * 2. / rows).max(SMALLEST) } else { WORDS }
    }
}

/// The room over the first line, with the way to a dictionary where the kanji
/// can't be read without one.
fn draw_top(hub: &Hub, room: Pixels, lacks: bool, p: Palette) -> AnyElement {
    let hub = hub.clone();
    h_flex()
        .w_full()
        .h(if lacks { room.max(px(72.)) } else { room })
        .px(px(SIDE))
        .justify_center()
        .when(lacks, |top| {
            top.child(
                parts::pill("dictionary", None, "Get a dictionary for the kanji", false, p)
                    .flex_none()
                    .on_click(move |_, window, cx| hub.sheet(Sheet::Dictionary, window, cx)),
            )
        })
        .into_any_element()
}

/// How large the words are on this page.
fn size_of(size: LyricsSize) -> f32 {
    match size {
        LyricsSize::Small => 18.,
        LyricsSize::Medium => WORDS,
        LyricsSize::Large => 28.,
        LyricsSize::Huge => 34.,
    }
}

/// How the settings want the lines.
#[derive(Clone, Copy)]
struct Looks {
    size: f32,
    middle: bool,
    /// A tap goes to where the line is sung.
    tap: bool,
    /// A tap says that the line is sung now.
    timing: bool,
}

fn draw_line(hub: &Hub, held: &Rc<Cell<Option<Instant>>>, line: &Line, n: usize, looks: Looks, colour: Hsla) -> AnyElement {
    let Looks { size, middle, tap, timing } = looks;
    let words = match &line.ruby {
        Some(parts) => ruby_line(parts, size).when(middle, |line| line.justify_center()),
        None => div().w_full().text_size(px(size)).line_height(px(size * 1.3)).child(line.text.clone()),
    };
    // What stands under them grows too, but less.
    let less = (1. + size / WORDS) / 2.;
    let (hub, held) = (hub.clone(), held.clone());
    v_flex()
        .id(("line", n))
        .w_full()
        .min_h(px(28.))
        .px(px(SIDE))
        .py(px(8.5))
        .text_color(colour)
        .font_weight(FontWeight::MEDIUM)
        .when(middle, |line| line.text_center())
        .child(words)
        .children(line.reading.clone().map(|reading| {
            let size = LATIN * less;
            div().w_full().pt(px(2.)).text_size(px(size)).line_height(px(size * 1.4)).font_weight(FontWeight::NORMAL).child(reading)
        }))
        .children(line.english.clone().map(|english| {
            div()
                .w_full()
                .pt(px(1.))
                .text_size(px(ENGLISH * less))
                .line_height(px(ENGLISH * less * 1.4))
                .font_weight(FontWeight::NORMAL)
                .italic()
                .child(english)
        }))
        .when_some(line.at.filter(|_| tap || timing), |row, at| {
            row.on_click(move |_, _, cx| {
                held.set(None);
                hub.session.update(cx, |session, cx| match timing {
                    true => session.sung_now(at, cx),
                    // A hair past where the line is sung, so that it is the one.
                    false => session.seek(session.sung_at(at) + 0.05, cx),
                });
            })
        })
        .into_any_element()
}

impl NowPlaying {
    pub(super) fn draw_lyrics(&mut self, seconds: f32, width: Pixels, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        self.lyrics.renew(session, width);
        if self.lyrics.follow(session, seconds) || session.translation == Translation::Working {
            window.request_animation_frame();
        }
        let body = match &session.lyrics {
            Lyrics::Ready(_) => self.draw_lines(p, cx),
            Lyrics::Unloaded => div().flex_1(),
            Lyrics::Loading => said("Looking for lyrics", None, p),
            Lyrics::Missing => said("No lyrics found", Some(&self.hub), p),
            Lyrics::Failed => said("The lyrics could not be fetched", Some(&self.hub), p),
        };
        v_flex()
            .size_full()
            .child(self.draw_lyrics_head(p, cx))
            .child(body)
            // Those are in the sheet while the lines are moved.
            .when(!self.hub.over.timing.get(), |all| all.child(self.draw_small_controls(p, cx)))
    }

    fn draw_lyrics_head(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let Some(track) = session.current() else { return div() };
        let told = self.lyrics.told.is_some_and(|told| told.elapsed() < TOLD);
        let news = news_of(session.translation).filter(|_| told || session.translation == Translation::Working);
        let under = news.map_or_else(|| SharedString::from(track.artist.clone()), SharedString::from);
        let shown = !session.english.is_empty() && session.show_english;
        let translate = session.can_translate().then(|| {
            // It breathes while it works.
            let strength = match session.translation {
                Translation::Working => 0.65 + 0.35 * (self.started.elapsed().as_secs_f32() * 4.).sin(),
                _ => 1.,
            };
            let colour = lit(shown, p);
            parts::icon_button("translate", Lucide::Languages, colour.opacity(strength), p).on_click(cx.listener(
                |this, _, _, cx| this.hub.session.update(cx, |session, cx| session.toggle_translation(false, cx)),
            ))
        });
        let time = timing_sheet::is_of_use(session).then(|| {
            let hub = self.hub.clone();
            let set = session.lyric_timing.is_set() || session.lyrics_choice() != LyricsChoice::Auto;
            parts::icon_button("lyrics-timing", Lucide::Timer, lit(set, p), p)
                .on_click(move |_, window, cx| hub.sheet(Sheet::Timing, window, cx))
        });
        let cover = parts::cover(track.cover.as_ref(), &track.album, px(40.), px(9.));
        self.head()
            .child(self.draw_close(p))
            .child(cover)
            .child(parts::two_lines(track.title.clone(), under, p.on_surface, p).pl(px(6.)))
            .children(translate)
            .children(time)
            .child(self.draw_menu(p))
    }

    fn draw_lines(&self, p: Palette, cx: &App) -> Div {
        let session = self.hub.session.read(cx);
        let looks = Looks {
            size: size_of(session.settings.lyrics_size),
            middle: session.own.lyrics_middle,
            tap: session.own.lyrics_tap && session.following().is_none(),
            timing: self.hub.over.timing.get(),
        };
        let fades = session.settings.lyrics_fade;
        let lines = self.lyrics.lines.clone();
        let timed = lines.iter().any(|line| line.at.is_some());
        let sung = match &session.lyrics {
            Lyrics::Ready(lines) if timed => current_lyric(lines, session.lyric_position()),
            _ => None,
        };
        let (hub, held) = (self.hub.clone(), self.lyrics.held.clone());
        let scrolled = self.lyrics.list.scroll_px_offset_for_scrollbar().y < px(-1.);
        let made = self.lyrics.made;
        let (room, lacks) = made.map_or((px(0.), false), |made| (made.room, made.lacks));
        let list = list(self.lyrics.list.clone(), move |n, _, _| match n.checked_sub(1).map(|n| (n, lines.get(n))) {
            None => draw_top(&hub, room, lacks, p),
            Some((n, Some(line))) => {
                let colour = match timed {
                    true if sung == Some(n) => p.primary,
                    true => p.on_surface_variant.opacity(0.78),
                    false => p.on_surface,
                };
                draw_line(&hub, &held, line, n, looks, colour)
            }
            // The last line has to come up out of the fade at least.
            Some((_, None)) => div().h(room.max(px(72.))).into_any_element(),
        });
        // Lines dissolve at the edges: the page's colour laid over them.
        let fade = |angle: f32| {
            div().absolute().left_0().right_0().bg(linear_gradient(
                angle,
                linear_color_stop(p.surface, 0.),
                linear_color_stop(p.surface.opacity(0.), 1.),
            ))
        };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(session.lyrics_roll(), |all| all.child(fingers(&self.lyrics.finger, &self.lyrics.held)))
            .child(list.size_full())
            .when(fades && scrolled, |all| all.child(fade(180.).top_0().h(px(36.))))
            .when(fades, |all| all.child(fade(0.).bottom_0().h(relative(0.18))))
    }
}

/// What stands in place of the lyrics. With the way to them, it can be tried
/// again.
fn said(text: &'static str, again: Option<&Hub>, p: Palette) -> Div {
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .child(parts::icon(Lucide::TextQuote, 36., p.outline))
        .child(div().text_size(px(15.)).text_color(p.on_surface_variant).child(text))
        .children(again.cloned().map(|hub| {
            parts::pill("again", Some(Lucide::RefreshCw), "Look again", false, p)
                .flex_none()
                .on_click(move |_, _, cx| hub.session.update(cx, |session, cx| session.look_again(cx)))
        }))
}

impl NowPlaying {
    /// The three dots: what can be done with the playing song.
    pub(super) fn draw_menu(&self, p: Palette) -> Stateful<Div> {
        let hub = self.hub.clone();
        parts::icon_button("menu", Lucide::EllipsisVertical, p.on_surface_variant, p).on_click(move |_, window, cx| {
            if let Some(track) = hub.session.read(cx).current().cloned() {
                hub.sheet(Sheet::Song { track: Box::new(track), queued: None, listed: None }, window, cx);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Line, Piece, Ruby, WORDS, breakable, rolled};

    fn piece(text: &str, reading: Option<&str>) -> Ruby {
        Ruby { text: text.into(), reading: reading.map(Into::into) }
    }

    /// What each part says, without the readings.
    fn said(parts: &[Vec<Piece>]) -> Vec<String> {
        parts.iter().map(|part| part.iter().map(|piece| piece.text.as_ref()).collect()).collect()
    }

    #[test]
    fn only_a_long_line_is_made_smaller() {
        let line = |text: &str| Line { at: None, text: text.to_string().into(), ruby: None, reading: None, english: None };
        assert_eq!(line("Hold me where the light begins").size_for_two(370.), WORDS);
        let long = line("新しい朝を待っている私たちは、長い長い坂道をゆっくりと登っていくのでしょう").size_for_two(370.);
        assert!((15. ..WORDS).contains(&long), "{long}");
        assert_eq!(line(&"あ".repeat(400)).size_for_two(370.), 15., "but never too small to read");
    }

    #[test]
    fn lyrics_without_times_go_by_with_the_song() {
        let shares = [0., 25., 62.5, 100., 137.5, 175., 200., 230.].map(|at| rolled(at, 200.));
        assert_eq!(shares, [0., 0., 0.25, 0.5, 0.75, 1., 1., 1.]);
        assert_eq!([rolled(0., 0.), rolled(30., 0.)], [0., 0.], "a song whose length nobody knows");
    }

    #[test]
    fn a_line_that_fits_stays_as_it_is() {
        let line = vec![piece("君", Some("きみ")), piece("の", None), piece("声", Some("こえ")), piece("が聞こえる", None)];
        assert_eq!(said(&breakable(line, 330.)), ["君", "の", "声", "が聞こえる"]);
    }

    #[test]
    fn a_long_one_can_be_broken_nearly_everywhere() {
        let line = vec![piece("夜", Some("よる")), piece("のひかりがまたたいている", None)];
        let parts = breakable(line, 200.);
        assert_eq!(said(&parts), ["夜", "の", "ひ", "か", "り", "が", "ま", "た", "た", "い", "て", "い", "る"]);
        assert_eq!(parts[0][0].reading.as_deref(), Some("よる"));
    }

    #[test]
    fn no_row_begins_with_a_mark_or_ends_with_a_bracket() {
        let line = vec![
            piece("「", None),
            piece("空", Some("そら")),
            piece("」、ちょっと", None),
            piece("待", Some("ま")),
            piece("って。", None),
        ];
        assert_eq!(said(&breakable(line, 100.)), ["「空」、", "ちょっ", "と", "待っ", "て。"]);
    }

    #[test]
    fn words_in_latin_letters_stay_whole_unless_they_are_endless() {
        let line = vec![piece("愛", Some("あい")), piece("I love you baby", None)];
        assert_eq!(said(&breakable(line, 100.)), ["愛", "I ", "love ", "you ", "baby"]);
        let parts = breakable(vec![piece("ooooooooooooooooooooooooooooooooooo", None)], 200.);
        assert!(said(&parts).iter().all(|part| part.chars().count() <= 12));
        assert_eq!(said(&parts).concat().chars().count(), 35, "nothing is lost");
    }

    #[test]
    fn a_reading_too_long_for_a_row_gives_way() {
        let long = piece("東京都渋谷区神宮前一丁目", Some("とうきょうとしぶやくじんぐうまえいっちょうめ"));
        let parts = breakable(vec![long], 120.);
        assert_eq!(parts.len(), 12);
        assert!(parts.iter().flatten().all(|piece| piece.reading.is_none()));
    }
}

//! Now playing: Player. The cover as large as the screen allows, what plays,
//! and the seek bar and buttons.

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::SourceKind;

use super::NowPlaying;
use super::controls::{Buttons, SIDE, lit};
use crate::look::material::{DISPLAY_FONT, Palette};
use crate::look::parts;
use crate::look::touch::pulled;
use crate::screens::{Page, Sheet, album, along, artist};
use crate::session::Twice;

/// The size of the song's name, and of one row of it.
const NAME: f32 = 25.;
const NAME_ROW: f32 = 29.;
/// Everything on the page but the cover and the song's name, with the least
/// room there may be between the buttons and the switcher.
const REST: f32 = 260.;

/// How soon the second of two taps has to come.
const TWICE: Duration = Duration::from_millis(350);
/// How long the heart shows over the cover after two taps liked the song.
pub(super) const LIKED: Duration = Duration::from_millis(900);

/// How wide the cover can be in a room of this size with a name of `rows`.
/// It gives way before anything else is cut off.
fn cover_side(room: Size<Pixels>, rows: usize) -> Pixels {
    let high = f32::from(room.height) - REST - NAME_ROW * rows as f32;
    px(high.min(f32::from(room.width - SIDE * 2.)).max(96.))
}

impl NowPlaying {
    pub(super) fn draw_player(&self, room: Size<Pixels>, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let Some(track) = session.current().cloned() else { return div() };
        let name = SharedString::from(track.title.replace('\n', " "));
        // Beside the name stands the heart.
        let beside = room.width - SIDE * 2. - parts::TOUCH;
        let rows = if name_width(&name, window) > beside { 2 } else { 1 };
        let side = cover_side(room, rows);
        // A tall phone has some to spare. Most of it stays above the
        // switcher, so that a thumb is still near everything.
        let spare = (room.height - px(REST + NAME_ROW * rows as f32) - side).clamp(px(0.), px(180.));

        let (key, liked) = (track.key(), session.is_liked(&track.key()));
        // The library may lack the song and have a page for its artist or album.
        let (library, listed) = (&session.library, session.is_listed(&key));
        let has_artist = listed || artist::find(library, &track.album_artist).is_some();
        let has_album = listed || album::find(library, &track.album_artist, &track.album).is_some();
        let (hub, artist) = (self.hub.clone(), track.album_artist.clone());
        let colour = if has_artist { p.primary } else { p.on_surface_variant };
        // Taller than its words: it reaches up beside the name, which does
        // nothing when tapped.
        let artist = div()
            .id("artist")
            .w_full()
            .h(parts::TOUCH)
            .mt(px(-20.))
            .flex()
            .items_end()
            .when(has_artist, |line| {
                line.active(|style| style.opacity(0.7))
                    .on_click(move |_, window, cx| hub.open(Page::Artist(artist.clone()), window, cx))
            })
            .child(div().min_w_0().truncate().text_size(px(15.5)).line_height(px(21.)).text_color(colour).child(track.artist.clone()));

        let (hub, page) = (self.hub.clone(), Page::Album { artist: track.album_artist.clone(), title: track.album.clone() });
        let local = session.source(&track.source_id).is_none_or(|source| matches!(source.kind, SourceKind::Local { .. }));
        let theirs = session.following().cloned();
        let group = session.group_name(18);
        let source = h_flex()
            .flex_none()
            .max_w(relative(0.45))
            .gap(px(5.))
            .text_size(px(12.))
            .child(parts::icon(if local { Lucide::Folder } else { Lucide::Server }, 13., p.on_surface_variant))
            .child(div().min_w_0().truncate().child(session.name_of(&track.source_id)));
        let album = h_flex()
            .w_full()
            .h(px(38.))
            .gap_4()
            .justify_between()
            .text_size(px(13.))
            .text_color(p.on_surface_variant)
            .child(
                div()
                    .id("album")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .when(has_album, |name| {
                        name.active(|style| style.opacity(0.7)).on_click(move |_, window, cx| hub.open(page.clone(), window, cx))
                    })
                    .child(div().min_w_0().truncate().child(track.album.clone())),
            )
            .map(|row| match (&theirs, group) {
                (Some(theirs), _) => row.child(along::pill(&self.hub, theirs, p)),
                (None, Some(name)) => row.child(along::group_pill(&self.hub, name, p)),
                (None, None) => row.child(source),
            });

        let heart = parts::icon_button("like", Lucide::Heart, lit(liked, p), p)
            .mt(px(-6.))
            .mr(px(-10.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.hub.session.update(cx, |session, cx| session.toggle_like(key.clone(), cx));
            }));

        let wide = f32::from(room.width);
        let (shift, strength) = self.skip.place(wide);
        let pushes = (session.own.cover_swipe && theirs.is_none()).then(|| {
            let view = cx.entity().downgrade();
            pulled(&self.skip.aside, move |by, _, _, _, cx| {
                view.update(cx, |this, cx| {
                    if let Some(to) = this.skip.moved(by, wide) {
                        this.hub.session.update(cx, |session, cx| session.skip(to, cx));
                    }
                    cx.notify();
                })
                .ok();
            })
        });
        let heart_over = self.liked.map(|since| since.elapsed().as_secs_f32() / LIKED.as_secs_f32()).filter(|part| *part < 1.).map(|part| {
            // Up quickly, a moment there, and gone.
            let shown = (part * 7.).min(1.) * ((1. - part) * 3.).min(1.);
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .opacity(shown)
                .child(parts::icon(if liked { Lucide::Heart } else { Lucide::HeartOff }, 84. + 12. * shown, white()))
        });

        let jump_over = self.jumped.map(|(since, by)| (since.elapsed().as_secs_f32() / LIKED.as_secs_f32(), by));
        let jump_over = jump_over.filter(|(part, _)| *part < 1.).map(|(part, by)| {
            let shown = ((1. - part) * 3.).min(1.);
            let label = if by < 0 { format!("−{} s", -by) } else { format!("+{by} s") };
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(0.5))
                .map(|half| if by < 0 { half.left_0() } else { half.right_0() })
                .flex()
                .items_center()
                .justify_center()
                .opacity(shown)
                .child(
                    div()
                        .px(px(18.))
                        .py(px(9.))
                        .rounded_full()
                        .bg(black().opacity(0.6))
                        .text_color(white())
                        .text_size(px(19.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
        });
        let quality = session.quality().filter(|_| session.own.player_quality);
        // As on a computer: what the song is, and a sign that there is more to
        // see behind it.
        let quality = quality.map(|quality| {
            h_flex()
                .max_w_full()
                .h(px(34.))
                .pl(px(14.))
                .pr(px(11.))
                .gap(px(7.))
                .rounded_full()
                .bg(p.surface_container_high)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.on_surface_variant)
                .child(div().min_w_0().truncate().child(quality))
                .child(parts::icon(Lucide::Info, 15., p.primary))
        });
        let path = self.hub.clone();
        let middle = room.width / 2.;

        // On a light page the same shade looks like dirt.
        let dark = if p.surface.l > 0.5 { 0.24 } else { 0.4 };
        let shade = BoxShadow::new(px(0.), px(14.), black().opacity(dark)).blur_radius(px(34.));
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .w_full()
                    .h(parts::TOUCH)
                    .px(px(6.))
                    .justify_between()
                    .child(self.draw_close(p))
                    .child(
                        // What it is leads to what becomes of it.
                        h_flex()
                            .id("quality")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .justify_center()
                            .active(|line| line.opacity(0.6))
                            .children(quality)
                            .on_click(move |_, window, cx| path.sheet(Sheet::Path, window, cx)),
                    )
                    .child(self.draw_menu(p)),
            )
            .child(
                h_flex().flex_none().w_full().pt(px(6.) + spare * 0.1).justify_center().child(
                    div()
                        .id("cover")
                        .relative()
                        .left(px(shift))
                        .opacity(strength)
                        .size(side)
                        .rounded(px(28.))
                        .shadow(vec![shade])
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            this.cover_tapped(event.position().x > middle, cx)
                        }))
                        .child(parts::cover(track.cover.as_ref(), &track.album, side, px(28.)))
                        .children(heart_over)
                        .children(jump_over)
                        .children(pushes),
                ),
            )
            .child(
                v_flex()
                    .flex_none()
                    .w_full()
                    .px(SIDE)
                    .pt(px(16.) + spare * 0.18)
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(NAME_ROW * rows as f32))
                                    .font_family(DISPLAY_FONT)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(NAME))
                                    .line_height(px(NAME_ROW))
                                    .line_clamp(rows)
                                    .text_ellipsis()
                                    .child(name),
                            )
                            .child(heart),
                    )
                    .child(artist)
                    .child(album)
                    .map(|all| match self.draw_video_tip(p, cx) {
                        Some(tip) => all.child(tip.mt(px(6.))),
                        None => all.child(self.draw_seek(p, cx).mt(px(6.))).child(self.draw_times(p, cx)),
                    })
                    .child(self.draw_buttons(Buttons::in_player(room), p, cx).mt(px(10.) + spare * 0.14)),
            )
    }
}

impl NowPlaying {
    /// One tap on the cover does nothing. Two do what the settings say. Where
    /// they jump, each further one jumps again.
    fn cover_tapped(&mut self, right: bool, cx: &mut Context<Self>) {
        let session = self.hub.session.read(cx);
        let (own, led) = (&session.own, session.following().is_some());
        let (does, by) = (own.cover_twice, own.jump_secs as i32 * if right { 1 } else { -1 });
        let twice = self.tapped.is_some_and(|before| before.elapsed() < TWICE);
        self.tapped = (!twice || does == Twice::Jump).then(Instant::now);
        if !twice || (does == Twice::Jump && led) {
            return;
        }
        self.hub.session.update(cx, |session, cx| match does {
            Twice::Nothing => {}
            Twice::Jump => session.jump(by as f32, cx),
            Twice::Pause => session.toggle(cx),
            Twice::Like => {
                if let Some(key) = session.current().map(|track| track.key()) {
                    session.toggle_like(key, cx);
                }
            }
        });
        if does == Twice::Like {
            self.liked = Some(Instant::now());
        }
        if does == Twice::Jump {
            let before = self.jumped.filter(|(since, was)| since.elapsed() < LIKED && was.signum() == by.signum());
            self.jumped = Some((Instant::now(), before.map_or(0, |(_, was)| was) + by));
        }
        cx.notify();
    }
}

/// How wide the song's name is on one row.
fn name_width(name: &SharedString, window: &Window) -> Pixels {
    let run = TextRun {
        len: name.len(),
        font: Font { weight: FontWeight::MEDIUM, ..font(DISPLAY_FONT) },
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(name.clone(), px(NAME), &[run], None).width()
}

#[cfg(test)]
mod tests {
    use super::{cover_side, px, size};

    #[test]
    fn the_cover_is_as_wide_as_the_page_where_there_is_room() {
        // An iPhone 11 without its clock, its bottom line and the switcher.
        assert_eq!(cover_side(size(px(414.), px(770.)), 1), px(358.));
        assert_eq!(cover_side(size(px(414.), px(770.)), 2), px(358.));
    }

    #[test]
    fn on_a_small_phone_it_gives_way() {
        // An iPhone SE.
        let room = size(px(375.), px(593.));
        let (one, two) = (cover_side(room, 1), cover_side(room, 2));
        assert!(one > px(280.) && one < px(319.), "{one:?}");
        assert_eq!(one - two, px(29.), "a second row of the name is taken from it");
        assert_eq!(cover_side(size(px(375.), px(200.)), 1), px(96.), "never nothing");
    }
}

//! What is seen of listening along: the button on Home, the list of who
//! listens to what, and who is listened along with.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::sources::Listener;

use super::lists::facts;
use super::{Hub, Sheet};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{Session, shortened};

/// How much is left of a button that does nothing while somebody else
/// chooses the songs.
pub const OFF: f32 = 0.35;

/// Who is listened along with, and whether their song sounds. The place for
/// it is narrow.
pub fn said(theirs: &Listener) -> String {
    let name = shortened(&theirs.user, 14);
    if theirs.paused { format!("{name} paused") } else { format!("With {name}") }
}

/// The button on Home, there while somebody else has a song on.
pub fn button(hub: &Hub, session: &Session, p: Palette) -> Option<Stateful<Div>> {
    let many = session.people().len();
    let colour = if session.following().is_some() { p.primary } else { p.on_surface_variant };
    let count = div()
        .absolute()
        .top(px(4.))
        .left(px(24.))
        .min_w(px(16.))
        .h(px(16.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(p.primary)
        .text_color(p.on_primary)
        .text_size(px(10.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(many.to_string());
    let hub = hub.clone();
    (many > 0).then(|| {
        parts::icon_button("people", Lucide::Users, colour, p)
            .relative()
            .child(count)
            .on_click(move |_, window, cx| hub.sheet(Sheet::People, window, cx))
    })
}

/// Who is listened along with, and a cross to leave.
pub fn pill(hub: &Hub, theirs: &Listener, p: Palette) -> Div {
    let hub = hub.clone();
    let colour = p.on_secondary_container;
    h_flex()
        .flex_none()
        .h(px(34.))
        .pl(px(13.))
        .gap(px(7.))
        .rounded_full()
        .bg(p.secondary_container)
        .text_color(colour)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .child(parts::icon(Lucide::Headphones, 15., colour))
        .child(said(theirs))
        // Larger than it looks, for a thumb.
        .child(
            div()
                .id("leave-along")
                .flex_none()
                .w(px(40.))
                .h(parts::TOUCH)
                .ml(px(-7.))
                .my(px(-5.))
                .flex()
                .items_center()
                .justify_center()
                .active(|cross| cross.opacity(0.6))
                .on_click(move |_, _, cx| hub.session.update(cx, |session, cx| session.leave_along(cx)))
                .child(parts::icon(Lucide::X, 16., colour)),
        )
}

/// Who listens to what.
pub struct PeopleSheet {
    hub: Hub,
    /// Something was picked, and the sheet is on its way out.
    done: bool,
}

impl PeopleSheet {
    pub fn new(hub: Hub, cx: &mut Context<Self>) -> Self {
        hub.session.update(cx, |session, _| session.look_at_people(true));
        cx.observe(&hub.session, |_, _, cx| cx.notify()).detach();
        cx.on_release(|this, cx| this.hub.session.update(cx, |session, _| session.look_at_people(false))).detach();
        Self { hub, done: false }
    }

    /// Put the sheet away and do something with the session.
    fn act(&mut self, cx: &mut Context<Self>, does: impl FnOnce(&mut Session, &mut Context<Session>)) {
        if !std::mem::replace(&mut self.done, true) {
            self.hub.close_sheet(cx);
            self.hub.session.update(cx, does);
        }
    }

    fn draw_person(&self, n: usize, listener: &Listener, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let (track, follows) = (&listener.track, session.is_following(listener));
        let what = if listener.paused { "Paused".into() } else { track.artist.clone() };
        let end = if !follows && session.is_with_me(listener) {
            parts::quiet("With you", p).flex_none().pr(px(6.)).into_any_element()
        } else if follows {
            choice(("leave", n), None, "Leave", true, p)
                .on_click(cx.listener(|this, _, _, cx| this.act(cx, |session, cx| session.leave_along(cx))))
                .into_any_element()
        } else {
            let theirs = listener.clone();
            choice(("listen-along", n), Some(Lucide::Headphones), "Listen along", false, p)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let theirs = theirs.clone();
                    this.act(cx, |session, cx| session.listen_along(theirs, cx));
                }))
                .into_any_element()
        };
        h_flex()
            .flex_none()
            .w_full()
            .h(px(66.))
            .px(SIDE)
            .gap(px(13.))
            .child(
                div()
                    .flex_none()
                    .when(listener.paused, |cover| cover.opacity(0.55))
                    .child(parts::cover(track.cover.as_ref(), &track.album, px(48.), px(11.))),
            )
            .child(parts::two_lines(listener.user.clone(), facts([track.title.clone(), what]), p.on_surface, p))
            .child(end)
    }
}

/// What can be done about somebody: a pill, in a place a thumb finds.
fn choice(id: impl Into<ElementId>, picture: Option<Lucide>, label: &'static str, filled: bool, p: Palette) -> Stateful<Div> {
    let colour = if filled { p.on_primary } else { p.primary };
    div()
        .id(id)
        .flex_none()
        .h(px(48.))
        .flex()
        .items_center()
        .active(|style| style.opacity(0.7))
        .child(
            h_flex()
                .h(px(40.))
                .px(px(15.))
                .gap(px(7.))
                .rounded_full()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colour)
                .map(|pill| if filled { pill.bg(p.primary) } else { pill.border_1().border_color(p.outline) })
                .children(picture.map(|name| parts::icon(name, 16., colour)))
                .child(label),
        )
}

impl Render for PeopleSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let people: Vec<Listener> = self.hub.session.read(cx).people().into_iter().cloned().collect();
        let rows: Vec<Div> = people.iter().enumerate().map(|(n, listener)| self.draw_person(n, listener, p, cx)).collect();
        v_flex()
            .w_full()
            .child(parts::headline("Listening now", 23.).px(SIDE).pb(px(8.)))
            .when(rows.is_empty(), |sheet| {
                sheet.child(parts::quiet("Nobody else is listening right now.", p).px(SIDE).py(px(14.)))
            })
            .children(rows)
    }
}

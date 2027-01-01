//! What is seen of listening with others: the button on Home, the list of
//! the groups on one's Jellyfin and of who listens to what on a Navidrome, and
//! the group or the person one is with.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::sources::Listener;
use symphh_engine::together::{Group, State, names};

use super::lists::facts;
use super::{Hub, Sheet};
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::session::{NoGroups, Session, shortened};

/// How much is left of a button that does nothing while somebody else
/// chooses the songs.
pub const OFF: f32 = 0.35;

/// Who is listened along with, and whether their song sounds. The place for
/// it is narrow.
pub fn said(theirs: &Listener) -> String {
    let name = shortened(&theirs.user, 14);
    if theirs.paused { format!("{name} paused") } else { format!("With {name}") }
}

/// The button on Home, with how many there are to listen with. It is always
/// there where there can be groups, and else while somebody has a song on.
pub fn button(hub: &Hub, session: &Session, p: Palette) -> Option<Stateful<Div>> {
    let many = session.people().len() + session.groups().iter().map(|group| group.people.len()).sum::<usize>();
    let with = session.following().is_some() || session.group().is_some();
    let colour = if with { p.primary } else { p.on_surface_variant };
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
    (many > 0 || session.has_groups()).then(|| {
        parts::icon_button("people", Lucide::Users, colour, p)
            .relative()
            .when(many > 0, |button| button.child(count))
            .on_click(move |_, window, cx| hub.sheet(Sheet::People, window, cx))
    })
}

/// Who is listened along with, and a cross to leave.
pub fn pill(hub: &Hub, theirs: &Listener, p: Palette) -> Div {
    with_cross(hub, Lucide::Headphones, said(theirs), p, |session, cx| session.leave_along(cx))
}

/// The group one is in, and a cross to leave it.
pub fn group_pill(hub: &Hub, name: String, p: Palette) -> Div {
    with_cross(hub, Lucide::Users, name, p, |session, cx| session.leave_group(cx))
}

fn with_cross(hub: &Hub, sign: Lucide, label: String, p: Palette, leave: fn(&mut Session, &mut Context<Session>)) -> Div {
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
        .child(parts::icon(sign, 15., colour))
        .child(label)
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
                .on_click(move |_, _, cx| hub.session.update(cx, leave))
                .child(parts::icon(Lucide::X, 16., colour)),
        )
}

/// The groups, and who listens to what.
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

    /// A group, which has no cover: the server does not say what is on.
    fn draw_group(&self, n: usize, group: &Group, p: Palette, cx: &mut Context<Self>) -> Div {
        let end = if self.hub.session.read(cx).is_in(group) {
            choice(("leave-group", n), None, "Leave", true, p)
                .on_click(cx.listener(|this, _, _, cx| this.act(cx, |session, cx| session.leave_group(cx))))
        } else {
            let joined = group.clone();
            choice(("join", n), Some(Lucide::Headphones), "Join", false, p).on_click(cx.listener(move |this, _, _, cx| {
                let joined = joined.clone();
                this.act(cx, |session, cx| session.join_group(&joined, cx));
            }))
        };
        let sign = div()
            .flex_none()
            .size(px(48.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(11.))
            .bg(p.secondary_container)
            .child(parts::icon(Lucide::Users, 21., p.on_secondary_container));
        let people = names(group.people.iter().map(String::as_str));
        h_flex()
            .flex_none()
            .w_full()
            .h(px(66.))
            .px(SIDE)
            .gap(px(13.))
            .child(sign)
            .child(parts::two_lines(group.name.clone(), facts([people, state(group.state).into()]), p.on_surface, p))
            .child(end)
    }

    /// The groups on one's Jellyfin, and the way to start one.
    fn draw_groups(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let session = self.hub.session.read(cx);
        let groups: Vec<Group> = session.groups().into_iter().cloned().collect();
        let (none, inside) = (session.no_groups(), session.group().is_some() || session.is_joining());
        let about = match none {
            NoGroups::MayNot => "Your account on this server may not use groups.",
            NoGroups::OutOfReach => "Your Jellyfin can't be reached right now.",
            NoGroups::Asking | NoGroups::None => "Groups on your Jellyfin. Everyone in one shares a queue.",
        };
        let rows: Vec<Div> = groups.iter().enumerate().map(|(n, group)| self.draw_group(n, group, p, cx)).collect();
        let start = (!inside && !matches!(none, NoGroups::MayNot | NoGroups::OutOfReach)).then(|| {
            let start = parts::pill("start-group", Some(Lucide::Plus), "Start a group with your queue", true, p);
            h_flex().w_full().px(SIDE).pt(px(10.)).child(start.on_click(cx.listener(|this, _, _, cx| {
                this.act(cx, |session, cx| session.start_group(cx));
            })))
        });
        v_flex()
            .w_full()
            .child(parts::headline("Listen together", 23.).px(SIDE))
            .child(parts::quiet(about, p).px(SIDE).pt(px(2.)).pb(px(8.)).line_height(relative(1.4)))
            .children(rows)
            .children(start)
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

/// What a group is doing, in a word.
fn state(state: State) -> &'static str {
    match state {
        // They are about to go on.
        State::Playing | State::Waiting => "Playing",
        State::Paused => "Paused",
        State::Idle => "Nothing on",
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
        let session = self.hub.session.read(cx);
        let people: Vec<Listener> = session.people().into_iter().cloned().collect();
        let groups = session.has_groups().then(|| self.draw_groups(p, cx));
        // With groups to show, that nobody listens goes without saying.
        let listening = groups.is_none() || !people.is_empty();
        let rows: Vec<Div> = people.iter().enumerate().map(|(n, listener)| self.draw_person(n, listener, p, cx)).collect();
        v_flex()
            .w_full()
            .when(listening, |sheet| {
                sheet
                    .child(parts::headline("Listening now", 23.).px(SIDE).pb(px(8.)))
                    .when(rows.is_empty(), |sheet| {
                        sheet.child(parts::quiet("Nobody else is listening right now.", p).px(SIDE).py(px(14.)))
                    })
                    .children(rows)
            })
            .when(listening && groups.is_some(), |sheet| sheet.child(div().h(px(18.))))
            .children(groups)
    }
}

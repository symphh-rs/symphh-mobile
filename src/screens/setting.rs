//! The rows that settings are made of, wherever they stand: on the pages of
//! Settings and in the visualiser's sheet.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{Hub, Sheet};
use crate::look::bands::Bands;
use crate::look::graph::Graph;
use crate::look::material::Palette;
use crate::look::parts::{self, TOUCH};
use crate::look::slider::{self, Grips, Scale};
use crate::session::Session;

/// What the rows need of the page they are on.
#[derive(Clone)]
pub struct Rows {
    pub hub: Hub,
    pub grips: Grips,
    /// The equaliser's two kinds.
    pub bands: Bands,
    pub graph: Graph,
}

impl Rows {
    pub fn new(hub: Hub) -> Self {
        Self { hub, grips: Grips::default(), bands: Bands::default(), graph: Graph::default() }
    }

    /// Something to do with the session when a row is tapped.
    pub fn tapped(&self, does: impl Fn(&mut Session, &mut Context<Session>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let session = self.hub.session.clone();
        move |_, _, cx| session.update(cx, |session, cx| does(session, cx))
    }

    /// A row with a switch, tapped as a whole.
    pub fn switch(
        &self,
        id: &'static str,
        label: &'static str,
        about: Option<&'static str>,
        on: bool,
        p: Palette,
        set: impl Fn(&mut Session, bool, &mut Context<Session>) + 'static,
    ) -> Stateful<Div> {
        row(label, about.map(Into::into), Some(parts::toggle(on, p).into_any_element()), p)
            .id(id)
            .active(|row| row.opacity(0.7))
            .on_click(self.tapped(move |session, cx| set(session, !on, cx)))
    }

    /// One of a few in pills. `wide`: they share the whole width.
    pub fn pills<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        all: &[(&'static str, T)],
        chosen: T,
        wide: bool,
        p: Palette,
        set: fn(&mut Session, T, &mut Context<Session>),
    ) -> Div {
        let pills = all.iter().enumerate().map(|(n, &(label, value))| {
            let pill = parts::segment((id, n), value == chosen, p).text_size(px(13.));
            let pill = if wide { pill.flex_auto().px_0() } else { pill.flex_none().px(px(11.)) };
            pill.child(label).on_click(self.tapped(move |session, cx| set(session, value, cx)))
        });
        let track = parts::track(p).children(pills);
        if wide { track } else { track.w_auto().flex_none() }
    }

    /// A name with pills on its right.
    pub fn pill_row<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        all: &[(&'static str, T)],
        chosen: T,
        p: Palette,
        set: fn(&mut Session, T, &mut Context<Session>),
    ) -> Div {
        row(label, None, Some(self.pills(id, all, chosen, false, p, set).into_any_element()), p)
    }

    /// One of a few that are too many or too long for pills. They come up in
    /// a sheet.
    pub fn pick<T: Clone + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        all: Vec<(SharedString, T)>,
        chosen: &T,
        p: Palette,
        set: impl Fn(&mut Session, T, &mut Context<Session>) + 'static,
    ) -> Stateful<Div> {
        let at = all.iter().position(|(_, value)| value == chosen).unwrap_or(0);
        let said = all.get(at).map(|(name, _)| name.clone()).unwrap_or_default();
        let (hub, all, set) = (self.hub.clone(), Rc::new(all), Rc::new(set));
        self.leads(id, label, None, Some(said), p, move |window, cx| {
            let (session, picked, set) = (hub.session.clone(), all.clone(), set.clone());
            let pick = Sheet::Pick {
                title: label.into(),
                options: Rc::new(all.iter().map(|(name, _)| name.clone()).collect()),
                chosen: at,
                on_pick: Rc::new(move |n, _, cx| {
                    if let Some((_, value)) = picked.get(n) {
                        session.update(cx, |session, cx| set(session, value.clone(), cx));
                    }
                }),
            };
            hub.sheet(pick, window, cx);
        })
    }

    /// A row that leads on to something else, with what is set now.
    pub fn leads(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        about: Option<SharedString>,
        said: Option<SharedString>,
        p: Palette,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let right = h_flex()
            .flex_none()
            .max_w(relative(0.62))
            .gap(px(4.))
            .children(said.map(|said| parts::quiet(said, p).min_w_0().truncate()))
            .child(parts::icon(Lucide::ChevronRight, 20., p.on_surface_variant));
        row(label, about, Some(right.into_any_element()), p)
            .id(id)
            .active(|row| row.opacity(0.7))
            .on_click(move |_, window, cx| on(window, cx))
    }

    /// An amount. `tries` sets it, without saving, while a finger moves.
    pub fn amount(
        &self,
        id: &'static str,
        label: &'static str,
        said: impl Into<SharedString>,
        scale: Scale,
        value: f32,
        p: Palette,
        tries: impl Fn(&mut Session, f32, &mut Context<Session>) + 'static,
    ) -> Div {
        slider::slider(id, label, said, &self.grips, scale, value, p, self.slid(tries))
    }

    /// The same where a tap on what it is set to brings the `usual` back.
    pub fn amount_to_usual(
        &self,
        id: &'static str,
        label: &'static str,
        said: impl Into<SharedString>,
        scale: Scale,
        (value, usual): (f32, f32),
        p: Palette,
        tries: impl Fn(&mut Session, f32, &mut Context<Session>) + 'static,
    ) -> Div {
        slider::slider_to_usual(id, label, said, &self.grips, scale, (value, usual), p, self.slid(tries))
    }

    fn slid(
        &self,
        tries: impl Fn(&mut Session, f32, &mut Context<Session>) + 'static,
    ) -> impl Fn(f32, bool, &mut Window, &mut App) + 'static {
        let session = self.hub.session.clone();
        move |value, lifted, _, cx| {
            session.update(cx, |session, cx| {
                tries(session, value, cx);
                if lifted {
                    session.write_settings(cx);
                }
            });
        }
    }
}

/// What is set on the left, with a word about it, and what it is set to on
/// the right.
pub fn row(label: impl Into<SharedString>, about: Option<SharedString>, right: Option<AnyElement>, p: Palette) -> Div {
    h_flex()
        .min_h(TOUCH)
        .py(px(4.))
        .gap_3()
        .justify_between()
        .child(v_flex().flex_1().min_w_0().child(label.into()).children(about.map(|about| {
            div().text_size(px(12.)).line_height(relative(1.35)).text_color(p.on_surface_variant).child(about)
        })))
        .children(right)
}

/// A word about what stands over it.
pub fn spread(text: &'static str, p: Palette) -> Div {
    div().pt(px(6.)).text_size(px(12.)).line_height(relative(1.35)).text_color(p.on_surface_variant).child(text)
}

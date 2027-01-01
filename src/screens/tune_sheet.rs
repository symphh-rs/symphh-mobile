//! How the music plays, within reach of the player: what is set most often,
//! and the way to the rest.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::setting::Rows;
use super::settings::{Group, away, equaliser, fades, sound};
use super::{Hub, Page, Sheet};
use crate::look::material::Material as _;
use crate::look::parts::{self, SIDE};

pub struct TuneSheet {
    rows: Rows,
}

impl TuneSheet {
    pub fn new(hub: Hub, cx: &mut Context<Self>) -> Self {
        cx.observe(&hub.session, |_, _, cx| cx.notify()).detach();
        Self { rows: Rows::new(hub) }
    }
}

impl Render for TuneSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let (rows, hub) = (&self.rows, &self.rows.hub);
        let session = hub.session.read(cx);
        let effects = &session.settings.playback.effects;
        let curve = equaliser::name_of(effects, &session.own.curves);
        let sleep = SharedString::from(crate::session::away::said_sleep(session.sleep(), std::time::Instant::now()));
        let opens = |group: Group| {
            let hub = hub.clone();
            move |window: &mut Window, cx: &mut App| hub.open(Page::Setting(group), window, cx)
        };
        let (path, night) = (hub.clone(), hub.clone());
        v_flex()
            .px(SIDE)
            .text_size(px(15.))
            .child(parts::headline("Sound and playback", 23.).pb(px(8.)))
            .child(sound::draw_volume(rows, session, p))
            .child(sound::draw_bass(rows, session, p))
            .child(sound::draw_treble(rows, session, p))
            .child(sound::draw_speed(rows, session, p))
            .child(sound::draw_key(rows, session, p))
            .child(fades::draw_crossfade(rows, session, p))
            .child(rows.switch("tune-eq", "Equaliser", None, effects.eq_on, p, |session, on, cx| {
                session.change_settings(|settings| settings.playback.effects.eq_on = on, cx)
            }))
            .child(rows.leads("tune-curve", "Curve", None, Some(curve), p, opens(Group::Equaliser)))
            .child(rows.leads("tune-sleep", "Sleep timer", None, Some(sleep), p, move |window, cx| {
                away::pick_sleep(&night, window, cx)
            }))
            .child(rows.leads("tune-path", "Sound path", None, None, p, move |window, cx| path.sheet(Sheet::Path, window, cx)))
            .child(rows.leads("tune-all", "All sound settings", None, None, p, opens(Group::Sound)))
    }
}

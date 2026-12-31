//! Equaliser profiles for headphones, out of AutoEq's collection: found by
//! name, and set with a tap.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::autoeq::{self, Headphones};
use symphh_engine::words::plural;

use super::Hub;
use crate::look::field;
use crate::look::material::{Material as _, Palette};
use crate::look::parts::{self, SIDE};
use crate::phone;

/// More than this nobody reads through. Another letter finds it sooner.
const MOST: usize = 60;

enum List {
    Fetching,
    Here(Rc<Vec<Headphones>>),
    Failed,
}

pub struct Profiles {
    hub: Hub,
    input: Entity<InputState>,
    list: List,
    found: Vec<usize>,
    /// The one whose profile is on its way.
    wanted: Option<usize>,
    /// Asking for the list or for a profile. With the page, it ends.
    asking: Task<()>,
    _typed: Subscription,
}

impl Profiles {
    pub fn new(hub: Hub, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Name of your headphones"));
        let typed = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.look(cx),
            InputEvent::PressEnter { .. } => window.blur(cx),
            _ => {}
        });
        let mut this =
            Self { hub, input, list: List::Fetching, found: Vec::new(), wanted: None, asking: Task::ready(()), _typed: typed };
        this.fetch(window, cx);
        this
    }

    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list = List::Fetching;
        let asked = cx.background_executor().spawn(async { autoeq::headphones() });
        self.asking = cx.spawn_in(window, async move |this, cx| {
            let list = asked.await;
            this.update_in(cx, |this, window, cx| {
                match list {
                    Ok(all) => {
                        this.list = List::Here(Rc::new(all));
                        this.guess(window, cx);
                        this.look(cx);
                    }
                    Err(err) => {
                        log::warn!("AutoEq's list: {err:#}");
                        this.list = List::Failed;
                    }
                }
                cx.notify();
            })
            .ok();
        });
    }

    /// Those that are in now are most likely the ones that are looked for.
    fn guess(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (List::Here(all), Some(name)) = (&self.list, phone::headphones()) else { return };
        if self.input.read(cx).value().is_empty() && !autoeq::find(all, &name, 1).is_empty() {
            self.input.update(cx, |input, cx| input.set_value(name, window, cx));
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        if let List::Here(all) = &self.list {
            self.found = autoeq::find(all, &typed, MOST);
        }
        cx.notify();
    }

    fn pick(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let List::Here(all) = &self.list else { return };
        let Some(of) = all.get(n).cloned() else { return };
        window.blur(cx);
        self.wanted = Some(n);
        let name = of.name.clone();
        let asked = cx.background_executor().spawn(async move { autoeq::profile(&of) });
        self.asking = cx.spawn_in(window, async move |this, cx| {
            let profile = asked.await;
            this.update_in(cx, |this, window, cx| {
                this.wanted = None;
                cx.notify();
                match profile {
                    Ok(profile) => {
                        this.hub.session.update(cx, |session, cx| session.use_profile(profile, Some(name), cx));
                        this.hub.back(window, cx);
                    }
                    Err(err) => {
                        log::warn!("a profile of AutoEq's: {err:#}");
                        this.hub.session.update(cx, |session, cx| {
                            session.say("The profile could not be fetched. Is the phone online?", cx)
                        });
                    }
                }
            })
            .ok();
        });
        cx.notify();
    }

    fn draw_found(&self, all: &[Headphones], p: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let one = |&n: &usize| {
            let of = all.get(n)?;
            let fetching = self.wanted == Some(n);
            let under = if fetching { "Fetching…".into() } else { format!("Measured by {}", of.by) };
            let row = parts::row(("profile", n), fetching, p)
                .on_click(cx.listener(move |this, _, window, cx| this.pick(n, window, cx)))
                .child(parts::icon(Lucide::Headphones, 20., p.on_surface_variant))
                .child(parts::two_lines(of.name.clone(), under, p.on_surface, p));
            Some(row.into_any_element())
        };
        self.found.iter().filter_map(one).collect()
    }
}

/// Where the profiles come from.
fn draw_thanks(p: Palette) -> Div {
    let said = "Profiles by AutoEq, Jaakko Pasanen's free project, from measurements by oratory1990, crinacle, Rtings and others.";
    parts::quiet(said, p).px(SIDE).pt(px(18.)).text_size(px(12.)).line_height(relative(1.45))
}

impl Render for Profiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let typed = !self.input.read(cx).value().trim().is_empty();
        let body = match &self.list {
            List::Fetching => vec![parts::quiet("Fetching the list…", p).px(SIDE).pt(px(20.)).into_any_element()],
            List::Failed => vec![
                parts::empty(Lucide::CircleAlert, "AutoEq cannot be reached", "The list of headphones comes from the internet.", p)
                    .into_any_element(),
                h_flex()
                    .justify_center()
                    .child(
                        parts::pill("again", Some(Lucide::RefreshCw), "Try again", true, p)
                            .flex_none()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.fetch(window, cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ],
            List::Here(all) if !typed => {
                let said = format!("Search {} for yours. The equaliser is then set so that they sound even.", plural(all.len(), "profile"));
                vec![
                    parts::quiet(said, p).px(SIDE).pt(px(20.)).line_height(relative(1.45)).into_any_element(),
                    draw_thanks(p).into_any_element(),
                ]
            }
            List::Here(_) if self.found.is_empty() => vec![
                parts::empty(Lucide::Search, "Nothing found", "Try the maker's name, or only the model.", p).into_any_element(),
            ],
            List::Here(all) => {
                let mut body = self.draw_found(&all.clone(), p, cx);
                body.push(draw_thanks(p).into_any_element());
                body
            }
        };
        let end = px(16.) + self.hub.room_for_player(window, cx) + parts::keyboard(window);
        let input = &self.input;
        v_flex()
            .size_full()
            .child(parts::page_bar(&self.hub, Some("Find your headphones".into()), None, cx))
            .child(field::search("profiles-search", input, p, |window, cx| window.blur(cx), |_, _| {}, cx).mb(px(4.)))
            .child(
                div()
                    .id("profiles")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .child(v_flex().pb(end).children(body)),
            )
    }
}

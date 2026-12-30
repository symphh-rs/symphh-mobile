//! The Search tab.

use gpui_kit::*;

use super::Hub;

pub struct Search {
    #[allow(dead_code)]
    hub: Hub,
}

impl Search {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Search {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

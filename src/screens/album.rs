//! An album's page.

use gpui_kit::*;

use super::Hub;

pub struct Album {
    #[allow(dead_code)]
    hub: Hub,
}

impl Album {
    pub fn new(hub: Hub, _: String, _: String, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Album {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

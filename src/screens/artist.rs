//! An artist's page.

use gpui_kit::*;

use super::Hub;

pub struct Artist {
    #[allow(dead_code)]
    hub: Hub,
}

impl Artist {
    pub fn new(hub: Hub, _: String, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Artist {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

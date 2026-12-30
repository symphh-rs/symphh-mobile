//! Where the music comes from.

use gpui_kit::*;

use super::Hub;

pub struct Sources {
    #[allow(dead_code)]
    hub: Hub,
}

impl Sources {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Sources {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

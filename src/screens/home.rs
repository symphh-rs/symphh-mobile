//! The Home tab.

use gpui_kit::*;

use super::Hub;

pub struct Home {
    #[allow(dead_code)]
    hub: Hub,
}

impl Home {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

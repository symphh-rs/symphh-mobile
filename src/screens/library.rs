//! The Library tab.

use gpui_kit::*;

use super::Hub;

pub struct LibraryTab {
    #[allow(dead_code)]
    hub: Hub,
}

impl LibraryTab {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for LibraryTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

//! What comes up from the bottom.

use gpui_kit::*;

use super::Hub;

pub struct SheetView {
    #[allow(dead_code)]
    hub: Hub,
}

impl SheetView {
    pub fn new(hub: Hub, _: super::Sheet, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for SheetView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

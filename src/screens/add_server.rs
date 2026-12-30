//! Signing in to a server.

use gpui_kit::*;

use super::Hub;

pub struct AddServer {
    #[allow(dead_code)]
    hub: Hub,
}

impl AddServer {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for AddServer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

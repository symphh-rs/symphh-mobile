//! The Playlists tab.

use gpui_kit::*;

use super::Hub;

pub struct Playlists {
    #[allow(dead_code)]
    hub: Hub,
}

impl Playlists {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Playlists {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

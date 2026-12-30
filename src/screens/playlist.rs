//! A playlist's page: the liked songs, one of your own, or a server's.

use gpui_kit::*;

use super::Hub;

pub struct Playlist {
    #[allow(dead_code)]
    hub: Hub,
}

impl Playlist {
    pub fn new(hub: Hub, _: super::Page, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for Playlist {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

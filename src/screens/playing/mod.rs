//! What is playing, over the whole screen.

use gpui_kit::*;

use super::Hub;

pub struct NowPlaying {
    #[allow(dead_code)]
    hub: Hub,
}

impl NowPlaying {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }

    /// It comes up over the other screens, or is put away.
    pub fn set_open(&mut self, _open: bool, _: &mut Window, _: &mut Context<Self>) {}

    /// Whether what shows at the top is dark whatever the theme is, so that
    /// the phone's clock over it has to be light.
    pub fn is_dark(&self) -> bool {
        false
    }
}

impl Render for NowPlaying {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

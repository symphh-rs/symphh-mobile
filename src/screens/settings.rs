//! The settings.

use gpui_kit::*;

use super::Hub;

pub struct SettingsPage {
    #[allow(dead_code)]
    hub: Hub,
}

impl SettingsPage {
    pub fn new(hub: Hub, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { hub }
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

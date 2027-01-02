//! The settings in one file, to be brought back after the app was removed or
//! on another phone. Servers and what signs in to them are not in it.

use anyhow::{Context as _, Result, ensure};
use gpui_kit::Context;
use serde::{Deserialize, Serialize};
use symphh_engine::config::Settings;

use super::Session;
use super::own::Own;
use crate::phone;

/// The name the file is offered under.
const FILE: &str = "sympHH-settings.json";
/// Goes up when an older app could no longer read it.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Backup {
    /// Tells the file from any other.
    symphh_settings: u32,
    shared: Settings,
    phone: Own,
}

fn write(shared: &Settings, phone: &Own) -> Result<String> {
    let all = Backup { symphh_settings: VERSION, shared: shared.clone(), phone: phone.clone() };
    Ok(serde_json::to_string_pretty(&all)?)
}

/// `now` are the settings as they are, for what is not taken from a file.
fn read(text: &str, now: &Settings) -> Result<(Settings, Own)> {
    let mut all: Backup = serde_json::from_str(text).context("This file holds no settings of sympHH.")?;
    ensure!(all.symphh_settings <= VERSION, "This file is from a later sympHH.");
    // Which dictionaries are on this phone is no matter of taste.
    all.shared.japanese_dictionary = now.japanese_dictionary;
    all.shared.dictionaries_wanted = now.dictionaries_wanted.clone();
    all.shared.dictionary_asked = now.dictionary_asked;
    Ok((all.shared, all.phone))
}

impl Session {
    pub fn save_backup(&mut self, cx: &mut Context<Self>) {
        let text = match write(&self.settings, &self.own) {
            Ok(text) => text,
            Err(err) => return self.say(format!("Your settings could not be saved: {err:#}"), cx),
        };
        let saved = phone::save_text(FILE, text);
        cx.spawn(async move |this, cx| {
            // Going back without having picked a place is no failure to speak of.
            if saved.await == Ok(true) {
                this.update(cx, |this, cx| this.say("Your settings are saved", cx)).ok();
            }
        })
        .detach();
    }

    pub fn bring_back(&mut self, cx: &mut Context<Self>) {
        let opened = phone::open_text();
        cx.spawn(async move |this, cx| {
            let Ok(Some(text)) = opened.await else { return };
            this.update(cx, |this, cx| match read(&text, &this.settings) {
                Ok((shared, phone)) => {
                    this.try_own(|own| *own = phone, cx);
                    this.stream_as(|settings| *settings = shared, cx);
                    this.say("Your settings are back", cx);
                }
                Err(err) => {
                    log::warn!("a file of settings: {err:#}");
                    this.say(err.to_string(), cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use symphh_engine::config::{Settings, SourceConfig, SourceKind};

    use super::super::own::{Own, Tab};
    use super::{read, write};

    #[test]
    fn what_was_saved_comes_back() {
        let shared = Settings { wavy_seek: false, song_cache_mb: 2048, dictionary_asked: true, ..Default::default() };
        let phone = Own { first_tab: Tab::Library, compact: true, ..Default::default() };
        let now = Settings::default();
        let (back, own) = read(&write(&shared, &phone).unwrap(), &now).unwrap();
        assert_eq!(own, phone);
        assert_eq!(back, Settings { dictionary_asked: now.dictionary_asked, ..shared });
    }

    #[test]
    fn the_source_picked_on_another_phone_does_no_harm() {
        let shared = Settings { several_sources: true, shown_source: Some("there".into()), ..Default::default() };
        let (mut back, _) = read(&write(&shared, &Own::default()).unwrap(), &Settings::default()).unwrap();
        assert_eq!(back, shared);
        back.several_sources = false;
        let here = [SourceConfig::new("here".into(), SourceKind::Local { path: "/music".into() })];
        assert!(back.shows(&here, "here"));
    }

    #[test]
    fn another_file_is_refused() {
        let now = Settings::default();
        for text in ["", "[]", "{}", r#"{"theme": "dark"}"#] {
            assert_eq!(read(text, &now).unwrap_err().to_string(), "This file holds no settings of sympHH.");
        }
        let later = write(&now, &Own::default()).unwrap().replace("\"symphh_settings\": 1", "\"symphh_settings\": 2");
        assert_eq!(read(&later, &now).unwrap_err().to_string(), "This file is from a later sympHH.");
    }
}

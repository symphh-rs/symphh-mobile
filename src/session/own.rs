//! Settings that only the phone has. The ones it shares with the desktop app
//! are the engine's `Settings`.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::keep;
use crate::place::Place;

/// The visualiser's styles that only the phone has.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tall {
    Wave,
    Tunnel,
}

/// What is missing in the file, or not there at all, is as here. For the
/// visualiser that is as the desktop app draws it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    /// One of the phone's own styles, in place of the one in `Settings`.
    pub visual_tall: Option<Tall>,
    /// How strongly the visualiser answers to the sound, in percent.
    pub visual_strength: u32,
    /// How much more gently it moves than it has to, in percent.
    pub visual_smoothness: u32,
    /// How large it is drawn, in percent of the room there is.
    pub visual_size: u32,
    /// The cover stands in the middle of the styles that go round it.
    pub visual_cover: bool,
    /// The song's format and bitrate stand under its name there.
    pub visual_quality: bool,
    /// After how many seconds its buttons go. 0: they stay until it is tapped.
    pub visual_hides_after: u32,
    /// The screen stays on while it shows.
    pub visual_awake: bool,
}

impl Default for Own {
    fn default() -> Self {
        Self {
            visual_tall: None,
            visual_strength: 100,
            visual_smoothness: 0,
            visual_size: 100,
            visual_cover: true,
            visual_quality: true,
            visual_hides_after: 5,
            visual_awake: true,
        }
    }
}

const FILE: &str = "phone.json";

impl Own {
    pub fn load(place: &Place) -> Self {
        let file = place.config.join(FILE);
        let Ok(text) = std::fs::read_to_string(&file) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|err| {
            log::warn!("the phone's own settings could not be read: {err}");
            keep::set_aside(&file);
            Self::default()
        })
    }

    pub fn save(&self, place: &Place) -> Result<()> {
        keep::write(&place.config.join(FILE), &serde_json::to_string_pretty(self)?)
    }
}

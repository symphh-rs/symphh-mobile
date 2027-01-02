//! The pictures the app draws with: GPUI Kit's own icons and the further ones
//! of Lucide's it uses. An icon has to be listed here, or nothing shows.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    MusicIcons,
    [
        ArchiveRestore, ArrowLeft, ArrowUpDown, AudioLines, AudioWaveform, BookA, CalendarDays, Check, ChevronDown, ChevronRight,
        ChevronUp, Circle, CircleAlert, CircleCheck, CirclePlay, CloudDownload, Disc3, Download,
        EllipsisVertical, Eye, EyeOff, FileMusic, Film, Folder, Gauge, Github, Globe, GripVertical, HardDrive, Headphones, Heart, HeartOff, House,
        Images, Info, Languages, Library, ListEnd, ListMusic, ListPlus, ListStart, MicVocal, Monitor, Moon, Music, Music4,
        Palette, Pause, Play, Plus, RefreshCw, Repeat, Repeat1, RotateCcw, Search, Server, Settings, Shuffle, SkipBack,
        SkipForward, SlidersHorizontal, Smartphone, Tags, TextQuote, Timer, Trash, Users, Volume2, WholeWord, X,
    ]
);

/// The marks of those the About page thanks, by file name. Where each came
/// from is in `assets/credits/README.md`.
macro_rules! credit_marks {
    ($($name:literal),* $(,)?) => {
        fn credit_mark(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../../assets/credits/", $name)).as_slice()),)*
                _ => None,
            }
        }
    };
}

credit_marks![
    "apple-music.png",
    "feishin.png",
    "github.png",
    "google-fonts.png",
    "gpui-kit.png",
    "gpui.png",
    "jellyfin.png",
    "lindera.png",
    "lrclib.png",
    "lucide.png",
    "musicbrainz.png",
    "mymemory.png",
    "navidrome.png",
    "ncs.png",
    "poweramp.png",
    "rodio.png",
    "rust.png",
    "sudachidict.png",
    "symfonium.png",
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // The app's own mark, in one colour so that the theme can tint it.
        if path == "icons/symphh.svg" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../../assets/icons/symphh.svg"))));
        }
        if let Some(name) = path.strip_prefix("credits/") {
            return Ok(credit_mark(name).map(Cow::Borrowed));
        }
        if let Some(bytes) = MusicIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(MusicIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use gpui_kit::AssetSource as _;

    use super::AppAssets;

    fn named_in(folder: &Path, names: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                named_in(&path, names);
            } else if path.extension().is_some_and(|ending| ending == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                names.extend(text.split("Lucide::").skip(1).map(|rest| {
                    rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>()
                }));
            }
        }
        names.retain(|name| name.starts_with(|c: char| c.is_ascii_uppercase()));
    }

    /// `ListEnd` is drawn from `icons/list-end.svg`, `Repeat1` from `icons/repeat-1.svg`.
    fn file(name: &str) -> String {
        let mut file = String::new();
        for c in name.chars() {
            if !file.is_empty() && !c.is_ascii_lowercase() {
                file.push('-');
            }
            file.push(c.to_ascii_lowercase());
        }
        format!("icons/{file}.svg")
    }

    #[test]
    fn every_icon_that_is_used_can_be_drawn() {
        let mut names = BTreeSet::new();
        named_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut names);
        assert!(names.contains("Play") && names.len() > 30, "{names:?}");
        let blank = |name: &&String| !matches!(AppAssets.load(&file(name)), Ok(Some(_)));
        assert_eq!(names.iter().filter(blank).collect::<Vec<_>>(), Vec::<&String>::new(), "not in the list above");
    }
}

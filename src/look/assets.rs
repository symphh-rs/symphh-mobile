//! The pictures the app draws with: GPUI Kit's own icons and the further ones
//! of Lucide's it uses. An icon has to be listed here, or nothing shows.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    MusicIcons,
    [
        ArchiveRestore, ArrowLeft, ArrowUpDown, AudioLines, AudioWaveform, BookA, CalendarDays, Check, ChevronDown, ChevronRight,
        ChevronUp, Circle, CircleAlert, CircleCheck, CirclePlay, CloudDownload, Disc3, Download,
        EllipsisVertical, Eye, EyeOff, FileMusic, Folder, Github, Globe, GripVertical, HardDrive, Headphones, Heart, HeartOff, House,
        Images, Info, Languages, Library, ListEnd, ListMusic, ListPlus, ListStart, ListX, MicVocal, Monitor, Moon, Music, Music4,
        Palette, Pause, Pencil, Play, Plus, RefreshCw, Repeat, Repeat1, RotateCcw, Search, Server, Settings, Shuffle, SkipBack,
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

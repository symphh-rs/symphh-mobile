//! The pictures the app draws with: GPUI Kit's own icons and the further ones
//! of Lucide's it uses. An icon has to be listed here, or nothing shows.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    MusicIcons,
    [
        ArchiveRestore, ArrowLeft, ArrowUpDown, AudioLines, BookA, Check, ChevronDown, ChevronRight,
        ChevronUp, Circle, CircleAlert, CircleCheck, CirclePlay, CloudDownload, Disc3, Download,
        EllipsisVertical, Eye, EyeOff, Folder, GripVertical, HardDrive, Headphones, Heart, HeartOff, House,
        Info, Languages, Library, ListEnd, ListMusic, ListPlus, ListStart, MicVocal, Moon, Music, Music4,
        Palette, Pause, Play, Plus, RefreshCw, Repeat, Repeat1, Search, Server, Settings, Shuffle, SkipBack,
        SkipForward, SlidersHorizontal, TextQuote, Trash, X,
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // The app's own mark, in one colour so that the theme can tint it.
        if path == "icons/symphh.svg" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../../assets/icons/symphh.svg"))));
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

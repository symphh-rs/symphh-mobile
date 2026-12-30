//! Where the app keeps its files.

use std::path::PathBuf;

/// The folders the engine is given, and the file the app writes down what
/// happens in.
#[derive(Clone)]
pub struct Place {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// Songs the person puts on the phone. On an iPhone it is what the Files
    /// app shows as the app's folder, on Android the phone's Music folder.
    pub music: PathBuf,
    pub log: PathBuf,
    /// The app's own folder, which all of these are in.
    pub home: PathBuf,
}

impl Place {
    /// What the folder for the phone's own songs is called where the person
    /// sees it.
    pub fn music_folder(&self) -> String {
        if cfg!(target_os = "ios") {
            "the sympHH folder in the Files app".into()
        } else if cfg!(target_os = "android") {
            "the phone's Music folder".into()
        } else {
            self.music.display().to_string()
        }
    }

    /// On an iPhone, inside the app's own folder, which the system names in
    /// `HOME`: what is in `Documents` shows in the Files app and can be read
    /// from a computer, so the log goes there, and the rest goes under
    /// `Library`, out of sight.
    ///
    /// Anywhere else, a folder of its own under the user's cache, well away
    /// from the desktop app's files. `SYMPHH_MOBILE_HOME` names another.
    pub fn find() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into()));
        let place = if cfg!(target_os = "ios") {
            Self {
                config: home.join("Library/Application Support/symphh"),
                data: home.join("Library/Application Support/symphh/data"),
                cache: home.join("Library/Caches/symphh"),
                music: home.join("Documents"),
                log: home.join("Documents/symphh.log"),
                home,
            }
        } else {
            let base = std::env::var_os("SYMPHH_MOBILE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".cache/symphh-mobile-dev"));
            Self {
                config: base.join("config"),
                data: base.join("data"),
                cache: base.join("cache"),
                music: base.join("music"),
                log: base.join("symphh.log"),
                home: base,
            }
        };
        place.made()
    }

    /// On Android, in the two folders the system gives the app: one that
    /// nothing else can read, and one that a computer the phone is plugged
    /// into can, which is for the log.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn on_android(private: Option<PathBuf>, shared: Option<PathBuf>) -> Self {
        let files = private.unwrap_or_else(|| "/data/data/io.github.symphhrs.symphh/files".into());
        let home = files.parent().map_or_else(|| files.clone(), PathBuf::from);
        // The shared one is `Android/data/<app>/files` on the phone's storage,
        // which is another for each person who uses the phone.
        let storage = shared.as_deref().and_then(|folder| folder.ancestors().nth(4));
        let storage = storage.map_or_else(|| PathBuf::from("/storage/emulated/0"), PathBuf::from);
        Self {
            config: files.join("config"),
            data: files.join("data"),
            cache: home.join("cache/symphh"),
            music: storage.join("Music"),
            log: shared.unwrap_or(files).join("symphh.log"),
            home,
        }
        .made()
    }

    /// The engine makes its own three. The log's folder is ours to make.
    fn made(self) -> Self {
        if let Some(folder) = self.log.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::create_dir_all(&self.cache);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_folders_are_the_ones_of_the_person_using_the_phone() {
        let base = std::env::temp_dir().join(format!("symphh-place-{}", std::process::id()));
        let private = base.join("data/user/10/app/files");
        let shared = base.join("storage/emulated/10/Android/data/app/files");
        let place = Place::on_android(Some(private.clone()), Some(shared.clone()));
        assert_eq!(place.music, base.join("storage/emulated/10/Music"));
        assert_eq!(place.log, shared.join("symphh.log"));
        assert_eq!(place.config, private.join("config"));
        assert_eq!(place.cache, base.join("data/user/10/app/cache/symphh"));
        assert!(place.cache.is_dir() && shared.is_dir());
        std::fs::remove_dir_all(base).unwrap();
    }
}

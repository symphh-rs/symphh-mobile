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
    /// app shows as the app's folder.
    pub music: PathBuf,
    pub log: PathBuf,
    /// The app's own folder, which all of these are in.
    pub home: PathBuf,
}

impl Place {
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
        // The engine makes its own three. The log's folder is ours to make.
        if let Some(folder) = place.log.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::create_dir_all(&place.cache);
        place
    }
}

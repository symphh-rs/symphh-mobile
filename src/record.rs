//! A file the app writes down what happens in, to be read off the phone.
//!
//! On a phone there is no terminal to look at. What the app and the engine
//! log, and a panic if there is one, go into `symphh.log`, which on an iPhone
//! lies in the app's Documents: the Files app shows it, and a computer the
//! phone is plugged into can copy it. On Android it lies in
//! `Android/data/io.github.symphhrs.symphh/files`, and what is printed goes to
//! the system's log too.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

struct Record {
    file: Mutex<File>,
    since: Instant,
}

impl log::Log for Record {
    /// What the app and the engine say, and from everything else only what
    /// went wrong: the libraries underneath are talkative.
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        // The backend for Android is the app's to keep an eye on as well.
        let ours = ["symphh", "gpui_platform_android"].iter().any(|name| metadata.target().starts_with(name));
        metadata.level() <= if ours { log::Level::Info } else { log::Level::Warn }
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{:>8.3} {:5} {} {}\n",
            self.since.elapsed().as_secs_f32(),
            record.level(),
            record.target(),
            record.args()
        );
        eprint!("{line}");
        if let Ok(mut file) = self.file.lock() {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.file.lock() {
            let _ = file.flush();
        }
    }
}

/// Start writing to `path`, a new file each time the app starts. A panic is
/// written there too, with where it came from, before the app goes down.
pub fn start(path: &Path) {
    let Ok(file) = OpenOptions::new().create(true).write(true).truncate(true).open(path) else {
        eprintln!("can't write the log at {}", path.display());
        return;
    };
    let for_panics = file.try_clone().ok();
    let record = Record { file: Mutex::new(file), since: Instant::now() };
    if log::set_boxed_logger(Box::new(record)).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }

    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(mut file) = for_panics.as_ref().and_then(|file| file.try_clone().ok()) {
            let trace = std::backtrace::Backtrace::force_capture();
            let _ = writeln!(file, "PANIC {info}\n{trace}");
            let _ = file.flush();
        }
        earlier(info);
    }));
}

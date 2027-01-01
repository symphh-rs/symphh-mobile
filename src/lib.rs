//! sympHH for phones: the desktop player's engine under screens made for a
//! finger. On a computer the same app opens as a window the size of a phone,
//! which is how its screens are worked on.
//!
//! It is a library because Android loads an app as one. Everywhere else
//! `main.rs` is the program, and calls `run`.

#![recursion_limit = "256"]

mod deck;
mod heard;
mod look;
mod mixes;
mod order;
mod phone;
mod place;
mod record;
mod screens;
mod session;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{AppContext as _, WindowOptions};

/// Start the app, on an iPhone or a computer. Returns when it is over.
#[cfg(not(target_os = "android"))]
pub fn run() {
    start(place::Place::find());
}

/// Where Android starts the app, on a thread of its own, each time its
/// activity is made.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    let place = place::Place::on_android(app.internal_data_path(), app.external_data_path());
    gpui_platform_android::init(app);
    let ended = std::panic::catch_unwind(move || start(place));
    // Over: the person put the app away, or it broke. Android would keep the
    // process and later start the app in it a second time, on top of what the
    // first left behind (the engine's folders and names are given once), so
    // the process goes too. By `_exit`, which does not run what libraries want
    // done at an exit: other threads still use them.
    //
    // SAFETY: takes a number and does not return.
    unsafe { libc::_exit(if ended.is_ok() { 0 } else { 1 }) }
}

/// GPUI on what it runs on here.
fn application() -> gpui::Application {
    #[cfg(target_os = "android")]
    return gpui::Application::with_platform(gpui_platform_android::current_platform(false));
    #[cfg(not(target_os = "android"))]
    return gpui_platform::application();
}

fn start(place: place::Place) {
    record::start(&place.log);

    // Before anything else of the engine is used: who is asking, and where
    // its files go.
    symphh_engine::program::set_client("symphh-mobile", env!("CARGO_PKG_VERSION"));
    symphh_engine::program::set_device(if cfg!(target_os = "ios") {
        "iPhone"
    } else if cfg!(target_os = "android") {
        "Android phone"
    } else {
        "Desktop"
    });
    symphh_engine::config::set_dirs(symphh_engine::config::Dirs {
        config: place.config.clone(),
        data: place.data.clone(),
        cache: place.cache.clone(),
    });
    log::info!(
        "sympHH {} on {} ({}), log at {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        place.log.display()
    );

    application().with_assets(look::assets::AppAssets).run(move |cx| {
        // The app brings every font it draws with, and they go in first.
        //
        // On an iPhone GPUI cannot use the system's own fonts (it fails to
        // read them, and says so in the log), and it panics when a font is
        // asked for that neither exists nor has a stand-in among the names it
        // falls back to. GPUI Kit asks for a fixed-width font as it starts,
        // "DejaVu Sans Mono" on anything that is not a Mac or Windows, which
        // stopped the app at launch. So: Rubik and Gabarito for the screens,
        // DejaVu Sans Mono for the Kit, and DejaVu Sans because it is one of
        // the names GPUI falls back to, so that a font nobody brought ends in
        // a plain letter and not in a panic.
        let fonts = cx.text_system().add_fonts(vec![
            include_bytes!("../assets/fonts/Rubik-Regular.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/Rubik-Medium.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/Rubik-SemiBold.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/Gabarito-Medium.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/Gabarito-SemiBold.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/DejaVuSans.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/DejaVuSansMono.ttf").as_slice().into(),
        ]);
        if let Err(error) = fonts {
            log::warn!("the app's fonts could not be loaded: {error:#}");
        }

        // GPUI Kit's parts need setting up once, and their text set in the
        // app's font. The colours come with the session, from what is playing.
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        Theme::global_mut(cx).font_family = look::material::TEXT_FONT.into();

        let session = cx.new(|cx| session::Session::start(place, cx));
        let options = window_options(cx);
        // Through the Kit, which puts its own root around the screen: its
        // text fields need one.
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| screens::Shell::new(session, window, cx))
        });
        // Said in the log either way, since on a phone that is all there is
        // to look at when nothing shows.
        cx.spawn(async move |_| match opened.await {
            Ok(_) => log::info!("the window is open"),
            Err(error) => log::error!("the window could not be opened: {error:#}"),
        })
        .detach();
        cx.activate(true);
    });
}

/// A phone gives the app its whole screen.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn window_options(_: &mut gpui_kit::App) -> WindowOptions {
    WindowOptions::default()
}

/// On a computer: a window the size of an iPhone's screen in points, or of
/// the size `SYMPHH_MOBILE_WINDOW` gives, as "414x896".
#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn window_options(cx: &mut gpui_kit::App) -> WindowOptions {
    use gpui_kit::{TitlebarOptions, WindowBounds, px, size};

    let asked = std::env::var("SYMPHH_MOBILE_WINDOW").ok();
    let asked = asked.as_deref().and_then(|size| size.split_once('x'));
    let (width, height) = asked.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((390., 844.));
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(width), px(height)), cx)),
        app_id: Some("symphh-mobile".into()),
        titlebar: Some(TitlebarOptions { title: Some("sympHH".into()), ..Default::default() }),
        ..Default::default()
    }
}

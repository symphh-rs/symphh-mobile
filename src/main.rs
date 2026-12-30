//! sympHH for phones.
//!
//! So far a bare test app: one screen that plays a tone through sympHH's
//! engine. It is here to find out what works on a phone (GPUI drawing and
//! taking touches, the engine's sound, playing on with the screen locked)
//! before the real screens are built on it. On a computer the same app opens
//! as a window the size of a phone.

#![recursion_limit = "256"]

mod deck;
mod look;
mod order;
mod phone;
mod place;
mod record;
mod session;
mod sound;
mod tone;
mod trial;

use gpui::{AppContext as _, WindowOptions};

fn main() {
    let place = place::Place::find();
    record::start(&place.log);

    // Before anything else of the engine is used: who is asking, and where
    // its files go.
    symphh_engine::program::set_client("symphh-mobile", env!("CARGO_PKG_VERSION"));
    symphh_engine::program::set_device(if cfg!(target_os = "ios") { "iPhone" } else { "Desktop" });
    symphh_engine::config::set_dirs(symphh_engine::config::Dirs {
        config: place.config.clone(),
        data: place.data.clone(),
        cache: place.cache.clone(),
    });
    log::info!(
        "sympHH test app {} on {} ({}), log at {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        place.log.display()
    );

    gpui_platform::application().run(move |cx| {
        // The screen is dark, so the clock and the battery are drawn light.
        #[cfg(target_os = "ios")]
        gpui_platform_ios::ios::set_status_bar_style(gpui_platform_ios::StatusBarContentStyle::Light);

        // The app brings every font it draws with, and they go in first.
        //
        // On an iPhone GPUI cannot use the system's own fonts (it fails to
        // read them, and says so in the log), and it panics when a font is
        // asked for that neither exists nor has a stand-in among the names it
        // falls back to. GPUI Kit asks for a fixed-width font as it starts,
        // "DejaVu Sans Mono" on anything that is not a Mac or Windows, which
        // stopped the app at launch. So: the desktop app's Rubik and
        // Gabarito for the screens, DejaVu Sans Mono for the Kit, and DejaVu
        // Sans because it is one of the names GPUI falls back to, so that a
        // font nobody brought ends in a plain letter and not in a panic.
        let fonts = cx.text_system().add_fonts(vec![
            include_bytes!("../assets/fonts/Rubik-Regular.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/Rubik-Medium.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/Gabarito-Medium.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/DejaVuSans.ttf").as_slice().into(),
            include_bytes!("../assets/fonts/DejaVuSansMono.ttf").as_slice().into(),
        ]);
        if let Err(error) = fonts {
            log::warn!("the app's fonts could not be loaded: {error:#}");
        }

        // GPUI Kit's parts need setting up once, its theme told to be dark,
        // and its text set in the app's font, not the system's.
        gpui_kit::init(cx);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        gpui_kit::component::Theme::global_mut(cx).font_family = "Rubik".into();
        log::info!("GPUI Kit is set up");

        let options = window_options(cx);
        // Through the Kit, which puts its own root around the screen: its
        // text fields and overlays need one.
        let opened =
            gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| trial::Trial::new(place, window, cx)));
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
#[cfg(target_os = "ios")]
fn window_options(_: &mut gpui::App) -> WindowOptions {
    WindowOptions::default()
}

/// On a computer: a window the size of an iPhone's screen in points.
#[cfg(not(target_os = "ios"))]
fn window_options(cx: &mut gpui::App) -> WindowOptions {
    use gpui::{TitlebarOptions, WindowBounds, px, size};

    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(390.), px(844.)), cx)),
        app_id: Some("symphh-mobile".into()),
        titlebar: Some(TitlebarOptions { title: Some("sympHH".into()), ..Default::default() }),
        ..Default::default()
    }
}

//! What this is, and everyone it has to thank, drawn like the credits at the
//! end of a film. The desktop app has the same page.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::Card;
use crate::look::material::{DISPLAY_FONT, Palette};
use crate::look::parts::{self, SIDE};
use crate::screens::setting::{Rows, row};

const SOURCE_CODE: &str = "https://github.com/symphh-rs/symphh-mobile";
const FOR_COMPUTERS: &str = "https://github.com/symphh-rs/sympHH-desktop";

/// What stands before a name.
#[derive(Clone, Copy)]
enum Mark {
    /// Their own, where one could be had from them: a file in `assets/credits`.
    Own(&'static str),
    /// What they do, for those without.
    Sign(Lucide),
}
use Mark::{Own, Sign};

/// What for in a word or two, who, where they live, and their mark.
struct Credit(&'static str, &'static str, &'static str, Mark);

/// Free services sympHH asks for things, run by other people at their own cost.
const SERVICES: [Credit; 7] = [
    Credit("Lyrics", "LRCLIB", "https://lrclib.net", Own("lrclib.png")),
    Credit("Original titles", "Apple Music catalogue", "https://music.apple.com", Own("apple-music.png")),
    Credit("Which release", "MusicBrainz", "https://musicbrainz.org", Own("musicbrainz.png")),
    Credit("Album covers", "Cover Art Archive", "https://coverartarchive.org", Sign(Lucide::Images)),
    Credit("Translation", "MyMemory", "https://mymemory.translated.net", Own("mymemory.png")),
    Credit("Headphone profiles", "AutoEq", "https://autoeq.app", Sign(Lucide::Headphones)),
    Credit("Code and builds", "GitHub", SOURCE_CODE, Own("github.png")),
];

/// The software, data and fonts inside sympHH.
const BUILT_WITH: [Credit; 15] = [
    Credit("Language", "Rust", "https://www.rust-lang.org", Own("rust.png")),
    Credit("Interface", "GPUI", "https://github.com/zed-industries/gpui", Own("gpui.png")),
    Credit("On Android", "GPUI's Android proposal", "https://github.com/zed-industries/gpui/pull/861", Sign(Lucide::Smartphone)),
    Credit("Widgets", "GPUI Kit", "https://github.com/longbridge/gpui-kit", Own("gpui-kit.png")),
    Credit("Icons", "Lucide", "https://lucide.dev", Own("lucide.png")),
    Credit("Audio", "rodio, Symphonia, opus1 and rubato", "https://github.com/RustAudio/rodio", Own("rodio.png")),
    Credit("Speed", "timestretch", "https://github.com/robmorgan/timestretch-rs", Sign(Lucide::Gauge)),
    Credit("Tags", "Lofty", "https://github.com/Serial-ATA/lofty-rs", Sign(Lucide::Tags)),
    Credit("Japanese words", "Lindera and IPADIC", "https://github.com/lindera/lindera", Own("lindera.png")),
    Credit("Japanese dictionary", "SudachiDict", "https://github.com/WorksApplications/SudachiDict", Own("sudachidict.png")),
    Credit("Chinese readings", "pinyin", "https://github.com/mozillazg/rust-pinyin", Sign(Lucide::WholeWord)),
    Credit("Colour", "material-colors", "https://github.com/Aiving/material-colors", Sign(Lucide::Palette)),
    Credit("Network", "ureq", "https://github.com/algesten/ureq", Sign(Lucide::Globe)),
    Credit("Text typeface", "Rubik", "https://fonts.google.com/specimen/Rubik", Own("google-fonts.png")),
    Credit("Display typeface", "Gabarito", "https://fonts.google.com/specimen/Gabarito", Own("google-fonts.png")),
];

/// Where ideas came from, and what sympHH plays from.
const INSPIRED_BY: [Credit; 7] = [
    Credit("Plays from", "Navidrome", "https://www.navidrome.org", Own("navidrome.png")),
    Credit("Plays from", "Jellyfin", "https://jellyfin.org", Own("jellyfin.png")),
    Credit("One player, every source", "Symfonium", "https://symfonium.app", Own("symfonium.png")),
    Credit("Sound settings", "Poweramp", "https://powerampapp.com", Own("poweramp.png")),
    Credit("Finding lyrics", "Feishin", "https://github.com/jeffvli/feishin", Own("feishin.png")),
    Credit("Analysing sound", "cava", "https://github.com/karlstav/cava", Sign(Lucide::AudioLines)),
    Credit("Screenshot music", "NoCopyrightSounds", "https://ncs.io", Own("ncs.png")),
];

/// For the search over all settings, which has rows and no pages.
pub fn cards(rows: &Rows, p: Palette) -> Vec<Card> {
    let fact = |said: &'static str| Some(parts::quiet(said, p).flex_none().into_any_element());
    let link = |id: &'static str, name: &'static str, url: &'static str| {
        rows.leads(id, name, Some(url.trim_start_matches("https://").into()), None, p, move |_, cx| cx.open_url(url))
    };
    vec![
        Card::new()
            .line("sympHH version", row("sympHH", None, fact(env!("CARGO_PKG_VERSION")), p))
            .line("Licence GPL", row("Licence", None, fact("GPL-3.0"), p))
            .line("Source code GitHub", link("source-code", "Source code", SOURCE_CODE))
            .line("For computers desktop Linux Windows macOS", link("for-computers", "sympHH for computers", FOR_COMPUTERS)),
    ]
}

/// The page itself.
pub fn page(p: Palette) -> Div {
    let button = |id: &'static str, icon: Lucide, label: &'static str, filled: bool, url: &'static str| {
        parts::pill(id, Some(icon), label, filled, p).px(px(10.)).on_click(move |_, _, cx| cx.open_url(url))
    };
    v_flex()
        .w_full()
        .items_center()
        // The app itself, under a glow in the theme's colour.
        .child(
            v_flex()
                .w_full()
                .items_center()
                .px(SIDE)
                .pt(px(34.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(p.primary.opacity(0.17), 0.),
                    linear_color_stop(p.primary.opacity(0.), 1.),
                ))
                .child(svg().path("icons/symphh.svg").size(px(104.)).text_color(p.primary))
                .child(parts::headline("sympHH", 52.).font_weight(FontWeight::SEMIBOLD).line_height(px(56.)).pt(px(14.)))
                .child(
                    div()
                        .pt(px(6.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.primary)
                        .child(concat!("Version ", env!("CARGO_PKG_VERSION"))),
                )
                .child(
                    div()
                        .pt(px(8.))
                        .pb(px(20.))
                        .max_w(px(320.))
                        .text_center()
                        .line_height(relative(1.45))
                        .text_color(p.on_surface_variant)
                        .child("A music player for the songs on your phone, Navidrome and other Subsonic servers, and Jellyfin."),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(10.))
                        .child(button("about-source", Lucide::Github, "Source code", true, SOURCE_CODE))
                        .child(button("about-computers", Lucide::Monitor, "For computers", false, FOR_COMPUTERS)),
                ),
        )
        .child(act("MADE POSSIBLE BY", p))
        .child(cast("thanks-services", &SERVICES, p))
        .child(act("BUILT WITH", p))
        .child(cast("thanks-built", &BUILT_WITH, p))
        .child(act("INSPIRED BY", p))
        .child(cast("thanks-inspired", &INSPIRED_BY, p))
        .child(parts::headline("Thank you for listening.", 21.).pt(px(44.)))
        .child(
            parts::quiet("Free software under the GNU General\u{a0}Public\u{a0}License, version\u{a0}3.", p)
                .px(SIDE)
                .pt(px(4.))
                .pb(px(20.))
                .text_center()
                .line_height(relative(1.45)),
        )
}

/// An act's name between two thin rules.
fn act(name: &'static str, p: Palette) -> Div {
    let rule = || div().flex_1().h(px(1.)).bg(p.outline_variant);
    h_flex()
        .w_full()
        .px(SIDE)
        .pt(px(40.))
        .pb(px(12.))
        .gap(px(14.))
        .child(rule())
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(p.primary).child(name))
        .child(rule())
}

/// What each is for on the left, and who on the right. A name opens their site.
fn cast(group: &'static str, credits: &'static [Credit], p: Palette) -> Div {
    const MARK: Pixels = px(24.);
    v_flex().w_full().px(SIDE).children(credits.iter().enumerate().map(|(n, &Credit(role, name, url, mark))| {
        // Their own mark on a white tile, which is what most are drawn for.
        let tile = div().flex().flex_none().items_center().justify_center().size(MARK).rounded(px(7.));
        let mark = match mark {
            Own(file) => tile.bg(white()).child(img(SharedString::from(format!("credits/{file}"))).size(MARK).rounded(px(7.))),
            Sign(icon) => tile.bg(p.surface_container_highest).child(parts::icon(icon, 15., p.primary)),
        };
        h_flex()
            .id((group, n))
            .w_full()
            .min_h(px(42.))
            .py(px(5.))
            .gap(px(16.))
            .active(|line| line.opacity(0.6))
            .on_click(move |_, _, cx| cx.open_url(url))
            .child(
                div()
                    .w(relative(0.38))
                    .flex_none()
                    .text_right()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.on_surface_variant)
                    .child(role),
            )
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(-6.))
                    .font_family(DISPLAY_FONT)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(16.))
                    .line_height(px(20.))
                    .child(name),
            )
    }))
}

#[cfg(test)]
mod tests {
    use super::{BUILT_WITH, Credit, INSPIRED_BY, Mark, SERVICES};
    use crate::look::assets::AppAssets;
    use gpui_kit::AssetSource as _;

    #[test]
    fn every_mark_is_there() {
        for Credit(_, name, url, mark) in SERVICES.iter().chain(&BUILT_WITH).chain(&INSPIRED_BY) {
            assert!(url.starts_with("https://"), "{name}");
            if let Mark::Own(file) = mark {
                assert!(AppAssets.load(&format!("credits/{file}")).unwrap().is_some(), "{name}'s mark");
            }
        }
    }
}

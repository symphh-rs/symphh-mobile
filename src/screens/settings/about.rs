//! What this is, and whose.

use gpui_kit::prelude::*;
use gpui_kit::*;

use super::Card;
use crate::look::material::Palette;
use crate::look::parts;
use crate::screens::setting::{Rows, row};

const SOURCE_CODE: &str = "https://github.com/symphh-rs/symphh-mobile";

pub fn cards(rows: &Rows, p: Palette) -> Vec<Card> {
    let fact = |said: &'static str| Some(parts::quiet(said, p).flex_none().into_any_element());
    vec![
        Card::new()
            .line("sympHH version", row("sympHH", None, fact(env!("CARGO_PKG_VERSION")), p))
            .line("Licence GPL", row("Licence", None, fact("GPL-3.0"), p))
            .line(
                "Source code GitHub",
                rows.leads(
                    "source-code",
                    "Source code",
                    Some(SOURCE_CODE.trim_start_matches("https://").into()),
                    None,
                    p,
                    |_, cx| cx.open_url(SOURCE_CODE),
                ),
            )
            .line(
                "Lyrics LRCLIB translations MyMemory",
                parts::quiet("Lyrics come from LRCLIB, translations from MyMemory.", p).py(px(6.)).line_height(relative(1.4)),
            ),
    ]
}

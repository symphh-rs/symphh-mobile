//! Colours, how lists look, and which tabs there are.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::config::{ColorStyle, ThemeChoice};
use symphh_engine::home;

use super::{Card, Group};
use crate::look::material::{PALETTES, Palette};
use crate::look::parts::{self, TOUCH};
use crate::phone;
use crate::screens::Page;
use crate::screens::setting::Rows;
use crate::session::{AlbumsAs, Session, Tab};

const THEMES: [(&str, ThemeChoice); 4] = [
    ("System", ThemeChoice::System),
    ("Light", ThemeChoice::Light),
    ("Dark", ThemeChoice::Dark),
    ("Black", ThemeChoice::Black),
];
const STYLES: [(&str, ColorStyle); 5] = [
    ("Tonal", ColorStyle::Tonal),
    ("Vibrant", ColorStyle::Vibrant),
    ("Expressive", ColorStyle::Expressive),
    ("Faithful", ColorStyle::Faithful),
    ("Mono", ColorStyle::Mono),
];
const ROWS: [(&str, bool); 2] = [("Roomy", false), ("Compact", true)];
const ALBUMS: [(&str, AlbumsAs); 3] = [("2 across", AlbumsAs::Two), ("3 across", AlbumsAs::Three), ("List", AlbumsAs::List)];
const SIZES: [(&str, u32); 5] = [("80%", 80), ("90%", 90), ("100%", 100), ("110%", 110), ("125%", 125)];
pub const TABS: [(&str, Tab); 4] =
    [("Home", Tab::Home), ("Library", Tab::Library), ("Playlists", Tab::Playlists), ("Search", Tab::Search)];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let (settings, own) = (&session.settings, &session.own);
    let theme = rows.pills("theme", &THEMES, settings.theme, true, p, |session, theme, cx| {
        session.change_settings(|settings| settings.theme = theme, cx)
    });
    let style = rows.pills("colour-style", &STYLES, settings.color_style, true, p, |session, style, cx| {
        session.change_settings(|settings| settings.color_style = style, cx)
    });
    let sections = home::arranged(&settings.home);
    let shown = sections.iter().filter(|(_, on)| *on).count();
    let hub = rows.hub.clone();
    let tabs: Vec<_> = TABS.into_iter().filter(|(_, tab)| own.shows_tab(*tab)).map(|(name, tab)| (name.into(), tab)).collect();
    let mut bar = Card::named("Tabs");
    for (name, tab) in TABS.into_iter().filter(|(_, tab)| *tab != Tab::Home) {
        bar = bar.line(
            "Tabs shown hidden library playlists search",
            rows.switch(name, name, None, own.shows_tab(tab), p, move |session, on, cx| {
                session.change_own(
                    |own| {
                        own.hidden_tabs.retain(|hidden| *hidden != tab);
                        if !on {
                            own.hidden_tabs.push(tab);
                            if own.first_tab == tab {
                                own.first_tab = Tab::Home;
                            }
                        }
                    },
                    cx,
                )
            }),
        );
    }
    vec![
        Card::named("Colours")
            .line("Theme light dark black system night", div().py(px(4.)).child(theme))
            .line(
                "Colours from the cover",
                rows.switch("cover-colour", "Colours from the cover", None, settings.cover_color, p, |session, on, cx| {
                    session.change_settings(|settings| settings.cover_color = on, cx);
                }),
            )
            // Without a cover to take them from, the colours come from one of these.
            .line_if(!settings.cover_color, "Colour palette", || draw_palettes(rows, settings.palette, p).into_any_element())
            .line(
                "Colour style tonal vibrant expressive faithful mono",
                v_flex().py(px(4.)).gap(px(8.)).child("Colour style").child(style),
            ),
        Card::named("Lists")
            .line_if(phone::CAN_SCALE, "Size of everything text letters larger smaller", || {
                v_flex()
                    .py(px(4.))
                    .gap(px(8.))
                    .child("Size of everything")
                    .child(rows.pills("interface-size", &SIZES, settings.interface_size, true, p, |session, size, cx| {
                        session.change_settings(|settings| settings.interface_size = size, cx)
                    }))
                    .into_any_element()
            })
            .line(
                "Rows roomy compact height",
                rows.pill_row("rows", "Rows", &ROWS, own.compact, p, |session, compact, cx| {
                    session.change_own(|own| own.compact = compact, cx)
                }),
            )
            .line(
                "Covers in lists pictures",
                rows.switch("row-covers", "Covers in lists", None, own.row_covers, p, |session, on, cx| {
                    session.change_own(|own| own.row_covers = on, cx)
                }),
            )
            .line(
                "Albums grid columns across list",
                v_flex().py(px(4.)).gap(px(8.)).child("Albums in the Library").child(rows.pills(
                    "albums-as",
                    &ALBUMS,
                    own.albums_as,
                    true,
                    p,
                    |session, albums, cx| session.change_own(|own| own.albums_as = albums, cx),
                )),
            )
            .line(
                "Artist biographies about",
                rows.switch(
                    "artist-words",
                    "Artist biographies",
                    Some("What your servers write about them, on their pages"),
                    own.artist_words,
                    p,
                    |session, on, cx| session.change_own(|own| own.artist_words = on, cx),
                ),
            ),
        bar.line(
            "The app opens on first start tab",
            rows.pick("first-tab", "The app opens on", tabs, &own.first_tab, p, |session, tab, cx| {
                session.change_own(|own| own.first_tab = tab, cx)
            }),
        )
        .line(
            "What Home shows sections",
            rows.leads(
                "home-sections",
                "What Home shows",
                Some(format!("{shown} of {} sections", sections.len()).into()),
                None,
                p,
                move |window, cx| hub.open(Page::Setting(Group::Home), window, cx),
            ),
        ),
    ]
}

fn draw_palettes(rows: &Rows, chosen: u32, p: Palette) -> Div {
    let dots = PALETTES.iter().enumerate().map(|(n, &(_, seed))| {
        h_flex()
            .id(("palette", n))
            .flex_1()
            .h(TOUCH)
            .justify_center()
            .active(|dot| dot.opacity(0.7))
            .on_click(rows.tapped(move |session, cx| session.change_settings(|settings| settings.palette = seed, cx)))
            .child(
                div()
                    .size(px(32.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(seed))
                    .when(seed == chosen, |dot| {
                        dot.border_2().border_color(p.on_surface).child(parts::icon(Lucide::Check, 16., white()))
                    }),
            )
    });
    // The first and last stand at the card's edges, as the rows' words do.
    h_flex().mx(px(-6.)).children(dots)
}

/// Home's sections, each with a switch and the way up and down.
pub fn home_cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let own = &session.own;
    let top = Card::named("At the top")
        .line(
            "sympHH's sign icon logo",
            rows.switch("home-sign", "sympHH's sign", None, own.home_sign, p, |session, on, cx| {
                session.change_own(|own| own.home_sign = on, cx)
            }),
        )
        .line(
            "Mix buttons songs albums decade random",
            rows.switch("home-mixes", "Mixes", Some("Buttons that play songs, albums or a decade by chance"), own.home_mixes, p, |session, on, cx| {
                session.change_own(|own| own.home_mixes = on, cx)
            }),
        );
    let sections = home::arranged(&session.settings.home);
    let mut card = Card::named("Sections");
    for (n, &(section, on)) in sections.iter().enumerate() {
        let what = match section {
            // The desktop's has more in it.
            home::Section::Featured => "One album from your library, picked at random.",
            _ => section.what(),
        };
        let arrow = |id: &'static str, icon: Lucide, up: bool| {
            let goes = home::moved(&sections, section, up);
            let can = goes != sections;
            parts::icon_button((id, n), icon, if can { p.on_surface_variant } else { p.outline_variant }, p)
                .w(px(38.))
                .on_click(rows.tapped(move |session, cx| {
                    let saved = home::saved(&goes);
                    session.change_settings(|settings| settings.home = saved, cx)
                }))
        };
        let switched = home::switched(&sections, section, !on);
        let row = h_flex()
            .id(("home-section", n))
            .min_h(px(54.))
            .py(px(5.))
            .gap(px(2.))
            .active(|row| row.opacity(0.7))
            .on_click(rows.tapped(move |session, cx| {
                let saved = home::saved(&switched);
                session.change_settings(|settings| settings.home = saved, cx)
            }))
            .child(
                v_flex().flex_1().min_w_0().child(section.name()).child(
                    div().text_size(px(12.)).line_height(relative(1.35)).text_color(p.on_surface_variant).child(what),
                ),
            )
            // The banner stays at the top: it has a switch, and no arrows.
            .when(section.moves(), |row| {
                row.child(arrow("home-up", Lucide::ChevronUp, true)).child(arrow("home-down", Lucide::ChevronDown, false))
            })
            .child(div().pl(px(8.)).child(parts::toggle(on, p)));
        card = card.line("What Home shows sections", row);
    }
    vec![top, card]
}

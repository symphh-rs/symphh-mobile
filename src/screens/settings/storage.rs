//! What songs from servers are fetched as, and how many of them stay here.

use std::rc::Rc;

use gpui_kit::prelude::*;
use symphh_engine::config::{STREAMING_BITRATES, StreamingFormat};

use super::Card;
use crate::look::material::Palette;
use crate::phone;
use crate::screens::Sheet;
use crate::screens::setting::Rows;
use crate::session::Session;

const FORMATS: [(&str, StreamingFormat); 4] = [
    ("Original file", StreamingFormat::Original),
    ("Opus", StreamingFormat::Opus),
    ("AAC", StreamingFormat::Aac),
    ("MP3", StreamingFormat::Mp3),
];
/// The sizes offered for the songs kept from servers, in megabytes.
const ROOM: [u32; 6] = [500, 1024, 2 * 1024, 5 * 1024, 10 * 1024, 20 * 1024];

pub fn cards(rows: &Rows, session: &Session, p: Palette) -> Vec<Card> {
    let settings = &session.settings;
    let formats = FORMATS.iter().map(|&(name, format)| (name.into(), format)).collect();
    let rates = STREAMING_BITRATES.iter().map(|&rate| (format!("{rate} kbps").into(), rate)).collect();
    let most = settings.song_cache.then_some(settings.song_cache_mb);
    let (sizes, chosen) = rooms(most);
    let hub = rows.hub.clone();
    let mobile = on_mobile(rows, session, p);
    let copies = settings.streaming_format != StreamingFormat::Original;
    let mut cards = vec![
        Card::named(if phone::CAN_METER { "On Wi-Fi" } else { "From your servers" })
            .line(
                "Quality format original Opus AAC MP3 streaming transcode",
                rows.pick("streaming-format", "Quality", formats, &settings.streaming_format, p, |session, format, cx| {
                    session.stream_as(|settings| settings.streaming_format = format, cx)
                }),
            )
            // The song's own file has the bitrate it has.
            .line_if(copies, "Bitrate kbps streaming", || {
                rows.pick("streaming-bitrate", "Bitrate", rates, &settings.streaming_bitrate, p, |session, rate, cx| {
                    session.stream_as(|settings| settings.streaming_bitrate = rate, cx)
                })
                .into_any_element()
            }),
        mobile,
        Card::named("On this phone")
            .line(
                "Keep played songs storage cache offline",
                rows.leads(
                    "song-cache",
                    "Keep played songs",
                    Some(kept(most, session.cache_used).into()),
                    None,
                    p,
                    move |window, cx| {
                        let (session, picked) = (hub.session.clone(), sizes.clone());
                        let pick = Sheet::Pick {
                            title: "Keep songs from servers".into(),
                            options: Rc::new(sizes.iter().map(|size| said_room(*size).into()).collect()),
                            chosen,
                            on_pick: Rc::new(move |n, _, cx| {
                                if let Some(&size) = picked.get(n) {
                                    session.update(cx, |session, cx| session.keep_songs(size, cx));
                                }
                            }),
                        };
                        hub.sheet(pick, window, cx);
                    },
                ),
            )
            .line_if(session.cache_used.is_some_and(|used| used > 0), "Empty the storage delete cache clear", || {
                let session = rows.hub.session.clone();
                rows.leads(
                    "empty-cache",
                    "Empty it now",
                    Some("The songs stay on your server".into()),
                    None,
                    p,
                    move |_, cx| session.update(cx, |session, cx| session.empty_cache(cx)),
                )
                .into_any_element()
            }),
    ];
    // Without what only some phones say, there may be nothing in one.
    cards.retain(|card| !card.lines.is_empty());
    cards
}

/// What they are fetched as on mobile data.
fn on_mobile(rows: &Rows, session: &Session, p: Palette) -> Card {
    let own = &session.own;
    let mut formats = vec![("As on Wi-Fi".into(), None)];
    formats.extend(FORMATS.iter().map(|&(name, format)| (name.into(), Some(format))));
    let rates = STREAMING_BITRATES.iter().map(|&rate| (format!("{rate} kbps").into(), rate)).collect();
    let copies = own.mobile_format.is_some_and(|format| format != StreamingFormat::Original);
    let card = Card::named("On mobile data");
    if !phone::CAN_METER {
        return card;
    }
    card.line(
        "Quality format original Opus AAC MP3 streaming transcode cellular metered",
        rows.pick("mobile-format", "Quality", formats, &own.mobile_format, p, |session, format, cx| {
            session.stream_mobile(|own| own.mobile_format = format, cx)
        }),
    )
    .line_if(copies, "Bitrate kbps streaming cellular", || {
        rows.pick("mobile-bitrate", "Bitrate", rates, &own.mobile_bitrate, p, |session, rate, cx| {
            session.stream_mobile(|own| own.mobile_bitrate = rate, cx)
        })
        .into_any_element()
    })
}

/// The sizes to choose from, with what is set now among them, and its place.
/// `None` is to keep no songs.
fn rooms(set: Option<u32>) -> (Rc<Vec<Option<u32>>>, usize) {
    let mut sizes: Vec<Option<u32>> = std::iter::once(None).chain(ROOM.into_iter().map(Some)).collect();
    if !sizes.contains(&set) {
        sizes.push(set);
        sizes.sort();
    }
    let chosen = sizes.iter().position(|size| *size == set).unwrap_or(0);
    (Rc::new(sizes), chosen)
}

fn said_room(size: Option<u32>) -> String {
    match size {
        Some(size) => format!("Up to {}", megabytes(size as u64)),
        None => "None".into(),
    }
}

/// "Up to 2 GB, 340 MB now".
fn kept(most: Option<u32>, used: Option<u64>) -> String {
    let used = used.map(|bytes| match bytes.div_ceil(1024 * 1024) {
        0 => "none".to_string(),
        size => megabytes(size),
    });
    match (most, used) {
        // The song that plays stays until the next change.
        (None, Some(used)) if used != "none" => format!("None, {used} still here"),
        (None, _) => "None".into(),
        (most, Some(used)) => format!("{}, {used} now", said_room(most)),
        (most, None) => said_room(most),
    }
}

/// "340 MB", "1.5 GB", "20 GB".
fn megabytes(size: u64) -> String {
    match size as f64 / 1024. {
        few if few < 1. => format!("{size} MB"),
        some if some < 10. && some.fract() >= 0.05 => format!("{some:.1} GB"),
        many => format!("{many:.0} GB"),
    }
}

#[cfg(test)]
mod tests {
    // By name: all of GPUI would bring its own `test` along.
    use super::{ROOM, kept, rooms};

    #[test]
    fn a_size_from_elsewhere_is_among_those_to_choose_from() {
        let (sizes, chosen) = rooms(Some(2048));
        assert_eq!((sizes.len(), sizes[chosen]), (ROOM.len() + 1, Some(2048)));
        let (sizes, chosen) = rooms(Some(750));
        assert_eq!((sizes.len(), chosen, sizes[2]), (ROOM.len() + 2, 2, Some(750)));
        assert_eq!(rooms(None).1, 0);
    }

    #[test]
    fn what_is_kept_is_said_in_a_line() {
        assert_eq!(kept(Some(2048), Some(340 * 1024 * 1024)), "Up to 2 GB, 340 MB now");
        assert_eq!(kept(Some(500), Some(0)), "Up to 500 MB, none now");
        assert_eq!(kept(Some(1536), None), "Up to 1.5 GB");
        assert_eq!(kept(None, Some(0)), "None");
        assert_eq!(kept(None, Some(9_000_000)), "None, 9 MB still here");
    }
}

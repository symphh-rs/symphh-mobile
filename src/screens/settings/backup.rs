//! The settings to a file, and back.

use super::Card;
use crate::look::material::Palette;
use crate::screens::setting::Rows;

pub fn cards(rows: &Rows, p: Palette) -> Vec<Card> {
    let (save, open) = (rows.hub.session.clone(), rows.hub.session.clone());
    vec![
        Card::new()
            .line(
                "Save to a file export backup",
                rows.leads(
                    "save-backup",
                    "Save to a file",
                    Some("All that is set here, but no servers and no passwords".into()),
                    None,
                    p,
                    move |_, cx| save.update(cx, |session, cx| session.save_backup(cx)),
                ),
            )
            .line(
                "Bring back from a file import restore",
                rows.leads(
                    "open-backup",
                    "Bring back from a file",
                    Some("In place of what is set now".into()),
                    None,
                    p,
                    move |_, cx| open.update(cx, |session, cx| session.bring_back(cx)),
                ),
            ),
    ]
}

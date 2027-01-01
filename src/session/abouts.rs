//! What the person's own servers write about artists. It is asked for when an
//! artist's page is opened, and kept until the app closes.

use std::collections::HashMap;

use gpui::{Context, SharedString};
use symphh_engine::sources::{self, biography::listed_id};

use super::Session;

/// A biography, and the name of the source that it is from.
#[derive(Clone, Debug, PartialEq)]
pub struct About {
    pub text: SharedString,
    pub from: SharedString,
}

/// The answers, by the artists' names in the library: one that comes late is
/// still its own artist's, whatever page is open by then.
#[derive(Default)]
pub(super) struct Abouts {
    /// `None`: nothing was found, or it is being asked for.
    known: HashMap<String, Option<About>>,
    /// The artist whose page was opened last, where no server was known to
    /// list them yet.
    unlisted: Option<String>,
}

impl Abouts {
    /// Whether to ask about this artist now. Never twice for an answer.
    fn asks(&mut self, name: &str) -> bool {
        if self.known.contains_key(name) {
            return false;
        }
        self.known.insert(name.into(), None);
        true
    }

    /// `None`: no answer came. Then it is asked for again when the artist's
    /// page is next opened.
    fn answered(&mut self, name: &str, answer: Option<Option<About>>) {
        match answer {
            Some(about) => self.known.insert(name.into(), about),
            None => self.known.remove(name),
        };
    }

    fn of(&self, name: &str) -> Option<&About> {
        self.known.get(name)?.as_ref()
    }
}

impl Session {
    /// What is known about the artist of this name, to be shown.
    pub fn about(&self, name: &str) -> Option<&About> {
        self.abouts.of(name).filter(|_| self.own.artist_words)
    }

    /// An artist's page is opened: ask what there is about them. The first
    /// source that lists them is asked, and nobody else ever is.
    pub fn ask_about(&mut self, name: &str, cx: &mut Context<Self>) {
        self.abouts.unlisted = None;
        if !self.own.artist_words {
            return;
        }
        let listed = self.sources_on().find_map(|source| {
            let id = listed_id(self.artist_pictures.get(&source.id)?, name)?;
            Some((source.clone(), id.to_string()))
        });
        let Some((source, id)) = listed else {
            self.abouts.unlisted = Some(name.into());
            return;
        };
        if !self.abouts.asks(name) {
            return;
        }
        let (name, from) = (name.to_string(), SharedString::from(self.name_of(&source.id)));
        let task = cx.background_executor().spawn(async move { sources::biography(&source, &id) });
        cx.spawn(async move |this, cx| {
            let answer = task.await.inspect_err(|err| log::warn!("about an artist: {err:#}")).ok();
            this.update(cx, |this, cx| {
                this.abouts.answered(&name, answer.map(|text| text.map(|text| About { text: text.into(), from })));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A server told its artists: the one whose page is open may be among them.
    pub(super) fn ask_about_unlisted(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = self.abouts.unlisted.take() {
            self.ask_about(&name, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{About, Abouts};

    #[test]
    fn an_answer_is_shown_for_its_own_artist_only() {
        let about = |text: &str| About { text: text.to_string().into(), from: "Subsonic".into() };
        let mut abouts = Abouts::default();
        assert!(abouts.asks("Aki"));
        assert!(!abouts.asks("Aki"), "it was asked for");
        // Her page is closed and another's opened, and then her answer comes.
        assert!(abouts.asks("Kite"));
        abouts.answered("Aki", Some(Some(about("A singer."))));
        assert_eq!(abouts.of("Kite"), None);
        assert_eq!(abouts.of("Aki"), Some(&about("A singer.")));
        assert!(!abouts.asks("Aki"), "it is known");
    }

    #[test]
    fn nothing_to_tell_is_an_answer_and_no_answer_is_asked_for_again() {
        let mut abouts = Abouts::default();
        abouts.asks("Aki");
        abouts.answered("Aki", Some(None));
        assert_eq!(abouts.of("Aki"), None);
        assert!(!abouts.asks("Aki"));
        abouts.asks("Kite");
        abouts.answered("Kite", None);
        assert!(abouts.asks("Kite"));
    }
}

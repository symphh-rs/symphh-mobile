//! Previous and Next held down: the song is wound back or ahead.

use std::time::{Duration, Instant};

use gpui_kit::Context;

use super::Session;

/// How far one step goes, in seconds of the song.
const STEP: f32 = 5.;
/// So many seconds before the song's end it stops, and waits there: the song
/// is not to run out under the finger.
const SHORT: f32 = 2.;

/// A song that is being wound.
pub(super) struct Wind {
    back: bool,
    from: f32,
    since: Instant,
    /// Where the sound was last sent.
    sent: Option<f32>,
    /// Where it is to be sent as soon as it has come there.
    pub(super) ahead: Option<f32>,
}

/// Where a song is that was at `from` and is wound for so long: in steps, the
/// first at once, and quicker ones after 2 seconds and after 5.
fn wound(from: f32, back: bool, held: Duration, length: f32) -> f32 {
    let held = held.as_secs_f32();
    let steps = |since: f32, until: f32, every: f32| ((held.min(until) - since).max(0.) / every).floor();
    let by = STEP * (1. + steps(0., 2., 0.5) + steps(2., 5., 0.25) + steps(5., f32::MAX, 0.125));
    if back { (from - by).max(0.) } else { (from + by).min((length - SHORT).max(from)) }
}

impl Session {
    /// Wind the song back or ahead until `unwind`. False where there is none
    /// to wind, or somebody else chooses the place in it: a finger that held
    /// the button then only tapped it.
    pub fn wind(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        if self.loading || self.length() == 0. || self.company.leads() {
            return false;
        }
        self.wind = Some(Wind { back, from: self.position(), since: Instant::now(), sent: None, ahead: None });
        self.follow_wind(cx);
        true
    }

    /// The button was let go. The sound goes on from the place that shows.
    pub fn unwind(&mut self, cx: &mut Context<Self>) {
        let Some(wind) = self.wind.take() else { return };
        if let Some(to) = wind.ahead {
            self.seek(to, cx);
        }
        self.publish();
    }

    /// The place that shows while the sound is still on its way to another.
    pub(super) fn wound_to(&self) -> Option<f32> {
        self.wind.as_ref()?.ahead
    }

    /// Go on winding, with every tick. One jump at a time: the next is made
    /// once the sound has come to where the last one went.
    pub(super) fn follow_wind(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.wind = None;
        }
        let (length, said) = (self.length(), self.deck.said());
        let Some(wind) = &mut self.wind else { return };
        let to = wound(wind.from, wind.back, wind.since.elapsed(), length);
        let goes = wind.sent != Some(to);
        let Some(said) = said else {
            if goes {
                wind.ahead = Some(to);
                cx.notify();
            }
            return;
        };
        // Held at the end, the last seconds are played again and again.
        let runs_out = to > length - SHORT - 0.1 && said.position().as_secs_f32() > to + SHORT / 2.;
        if goes || runs_out {
            (wind.sent, wind.ahead) = (Some(to), None);
            self.seek(to, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use symphh_engine::scrobble::Listening;

    use super::wound;
    use crate::session::along::tests::along_with_sam;
    use crate::session::tests::with_session;

    /// From the 100th second of ten minutes, `held` for so many.
    fn after(back: bool, held: f32) -> f32 {
        wound(100., back, Duration::from_secs_f32(held), 600.)
    }

    #[test]
    fn winding_goes_in_steps_that_come_quicker() {
        assert_eq!([0., 0.4, 0.5, 1.9].map(|held| after(false, held)), [105., 105., 110., 120.]);
        assert_eq!(after(false, 3.), 145., "two steps a second, and after the second one four");
        assert_eq!(after(true, 3.), 55., "as far back");
        assert_eq!([5., 6.].map(|held| after(false, held)), [185., 225.], "and eight in the end");
    }

    #[test]
    fn a_song_is_not_wound_past_its_ends() {
        assert_eq!(after(true, 10.), 0.);
        assert_eq!([30., 60.].map(|held| after(false, held)), [598., 598.], "it does not run out");
        let late = wound(599., false, Duration::from_secs(1), 600.);
        assert_eq!(late, 599., "ahead is not back");
        assert_eq!(wound(0.5, false, Duration::ZERO, 1.), 0.5, "nor in a song that is nothing but its end");
    }

    #[test]
    fn only_a_song_of_ones_own_is_wound() {
        with_session("wind-along", |session, cx| {
            along_with_sam(session, cx);
            let sam = session.following().cloned().expect("somebody is listened along with");
            assert!(!session.wind(false, cx), "the finger only taps");
            assert!(session.wind.is_none());

            session.leave_along(cx);
            assert!(session.wind(false, cx));
            assert_eq!(session.position(), 47.);
            session.listen_along(sam, cx);
            assert!(session.wind.is_none(), "it was the song before that was wound");
            session.leave_along(cx);
            assert_eq!(session.position(), 47., "and it is kept where it was wound to");
        });
    }

    #[test]
    fn the_server_is_told_where_a_song_was_wound_to_when_it_is_let_go() {
        with_session("wind-told", |session, cx| {
            along_with_sam(session, cx);
            session.leave_along(cx);
            let now = Instant::now();
            let track = session.current().expect("there is a queue");
            let mut listening = Listening::begin(track, Duration::from_secs(42), 0);
            listening.said(false, 1., now - Duration::from_secs(5));
            session.listening = Some(listening);
            // Whether the server has the song at another place than it was wound to.
            let astray = |session: &super::Session, now| {
                session.listening.as_ref().is_some_and(|song| song.astray(Duration::from_secs(47), false, 1., now))
            };
            assert!(session.wind(false, cx));
            session.put_right();
            assert!(astray(session, now), "nothing is said while it is held");
            session.unwind(cx);
            session.put_right();
            assert!(!astray(session, now + Duration::from_secs(5)));
        });
    }
}

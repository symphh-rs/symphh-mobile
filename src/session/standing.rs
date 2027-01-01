//! Where the song stands, as its server takes it to be, and putting that
//! right.
//!
//! A Navidrome server works out by itself how far a song has got, from what it
//! was last told, and shows it to others who use it. "Listen along" in the
//! desktop app goes by that, so the server has to hear of it when the song is
//! moved, has to wait, or is played at another speed.

use std::time::{Duration, Instant};

use symphh_engine::library::Locator;
use symphh_engine::scrobble::Listening;
use symphh_engine::sources::PlayReport;

/// Whether the song is to be called sounding. `waiting`: it is silent because
/// more of it has yet to come, and `long`: it has been so for long enough to
/// say so. Nothing while that is not known yet: a short wait is not worth a
/// word, and whoever listens along would stop for it.
pub(super) fn sounds(playing: bool, waiting: bool, long: bool) -> Option<bool> {
    match (playing, waiting) {
        (false, _) => Some(false),
        (true, false) => Some(true),
        (true, true) => long.then_some(false),
    }
}

/// What the song's server is to be told because it has the song at another
/// place than `place`, or takes it to sound when it does not, or at another
/// speed. Only a Subsonic or Navidrome server is: Jellyfin is told how things
/// stand every few seconds as it is.
pub(super) fn put_right(
    listening: &mut Listening,
    place: Duration,
    sounding: bool,
    speed: f32,
    now: Instant,
) -> Option<PlayReport> {
    if !matches!(listening.track.locator, Locator::Subsonic(_)) || !listening.astray(place, sounding, speed, now) {
        return None;
    }
    listening.moved_to(place);
    Some(listening.still(!sounding))
}

/// The server is told this now: note what it takes to be so from here on.
pub(super) fn note(listening: &mut Listening, what: PlayReport, speed: f32, now: Instant) {
    let sounding = match what {
        PlayReport::Started { .. } => true,
        PlayReport::Paused { paused, .. } | PlayReport::Still { paused, .. } => !paused,
        // These say nothing of where a song stands that goes on.
        PlayReport::Played { .. } | PlayReport::Stopped { .. } => return,
    };
    listening.said(sounding, speed, now);
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphh_engine::library::Track;

    fn at(secs: f32) -> Duration {
        Duration::from_secs_f32(secs)
    }

    /// A song of a server, its server, and a clock. Every look at it is a
    /// tenth of a second after the one before, as in the app.
    struct Rig {
        listening: Listening,
        now: Instant,
        place: f32,
        speed: f32,
        told: Vec<PlayReport>,
    }

    impl Rig {
        /// It has just started, and the server was told.
        fn start(server: &str) -> Self {
            let track: Track = serde_json::from_value(serde_json::json!({
                "source_id": "s", "locator": { server: "1" }, "title": "A", "artist": "B", "album": "C",
                "album_artist": "B", "disc": 1, "number": 1, "secs": 200, "added": 0,
                "cover": null, "cover_id": null
            }))
            .unwrap();
            let listening = Listening::begin(&track, Duration::ZERO, 0);
            let mut rig = Self { listening, now: Instant::now(), place: 0., speed: 1., told: Vec::new() };
            rig.tell(rig.listening.started());
            rig.told.clear();
            rig
        }

        fn tell(&mut self, what: PlayReport) {
            note(&mut self.listening, what, self.speed, self.now);
            self.told.push(what);
        }

        /// So many seconds go by, in which the song plays or stands still.
        fn pass(&mut self, secs: f32, sounding: bool) {
            for _ in 0..(secs * 10.).round() as u32 {
                self.now += Duration::from_millis(100);
                if sounding {
                    self.place += 0.1 * self.speed;
                    let _ = self.listening.reached(at(self.place));
                }
                if let Some(what) = put_right(&mut self.listening, at(self.place), sounding, self.speed, self.now) {
                    self.tell(what);
                }
            }
        }

        fn seek(&mut self, to: f32) {
            self.place = to;
            self.listening.moved_to(at(to));
        }

        /// What was told since the last time: whether it was paused, and where.
        fn told(&mut self) -> Vec<(bool, f32)> {
            let told = std::mem::take(&mut self.told).into_iter().map(|what| match what {
                PlayReport::Still { at, paused } | PlayReport::Paused { at, paused } => {
                    (paused, (at.as_secs_f32() * 10.).round() / 10.)
                }
                other => panic!("not to be told here: {other:?}"),
            });
            told.collect()
        }
    }

    #[test]
    fn a_song_that_just_plays_needs_no_word() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(60., true);
        assert_eq!(rig.told(), []);
    }

    #[test]
    fn a_seek_is_told_once_forwards_and_backwards() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        rig.seek(120.);
        rig.pass(10., true);
        assert_eq!(rig.told(), [(false, 120.1)]);
        rig.seek(3.);
        rig.pass(10., true);
        assert_eq!(rig.told(), [(false, 3.1)]);
    }

    #[test]
    fn several_seeks_in_a_row_are_told_when_they_are_over() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        for to in [20., 40., 60., 80.] {
            rig.seek(to);
            rig.pass(0.2, true);
        }
        rig.pass(10., true);
        // The first at once, and where it ended up a second after that.
        assert_eq!(rig.told(), [(false, 20.1), (false, 80.5)]);
    }

    #[test]
    fn another_speed_is_told_once_and_then_reckoned_with() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        rig.speed = 2.;
        rig.pass(30., true);
        assert_eq!(rig.told(), [(false, 5.2)]);
    }

    #[test]
    fn a_pause_is_told_once_and_so_is_a_seek_in_it() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        rig.tell(rig.listening.paused(true));
        rig.pass(60., false);
        assert_eq!(rig.told(), [(true, 5.)]);
        rig.seek(90.);
        rig.pass(60., false);
        assert_eq!(rig.told(), [(true, 90.)]);
        rig.tell(rig.listening.paused(false));
        rig.pass(10., true);
        assert_eq!(rig.told(), [(false, 90.)]);
    }

    #[test]
    fn a_song_that_has_to_wait_is_told_to_stand_still() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        rig.pass(3., false);
        rig.pass(10., true);
        assert_eq!(rig.told(), [(true, 5.), (false, 5.1)]);
    }

    #[test]
    fn what_was_heard_is_counted_as_before() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        rig.seek(150.);
        rig.pass(40., true);
        assert_eq!(rig.told().len(), 1);
        // 45 seconds heard of 200, whatever was skipped.
        assert_eq!(rig.listening.reached(at(rig.place + 54.)), None);
        assert!(rig.listening.reached(at(rig.place + 56.)).is_some());
    }

    #[test]
    fn jellyfin_is_told_nothing_more_than_before() {
        let mut rig = Rig::start("Jellyfin");
        rig.pass(5., true);
        rig.seek(120.);
        rig.pass(5., true);
        rig.speed = 2.;
        rig.pass(5., true);
        rig.pass(5., false);
        assert_eq!(rig.told(), []);
    }

    #[test]
    fn what_counts_as_played_says_nothing_of_the_place() {
        let mut rig = Rig::start("Subsonic");
        rig.pass(5., true);
        rig.seek(120.);
        // Told in the moment after the seek, and not taken for a word about it.
        note(&mut rig.listening, PlayReport::Played { started: 0 }, 1., rig.now);
        rig.pass(5., true);
        assert_eq!(rig.told(), [(false, 120.1)]);
    }

    #[test]
    fn a_short_wait_is_not_worth_a_word() {
        assert_eq!(sounds(true, false, false), Some(true));
        assert_eq!(sounds(true, true, false), None, "it may go on in a moment");
        assert_eq!(sounds(true, true, true), Some(false));
        assert_eq!(sounds(false, false, false), Some(false));
        assert_eq!(sounds(false, true, false), Some(false), "paused is paused");
    }
}

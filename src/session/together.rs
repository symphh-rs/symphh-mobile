//! Listening together: the groups on one's Jellyfin servers, and being in one
//! of them. Everybody in it shares a queue, which takes the place of one's
//! own; that is put aside, and comes back afterwards.
//!
//! What to do and when is the engine's to say (`symphh_engine::together`).
//! Here it is done.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::Context;
use symphh_engine::config::{SourceConfig, SourceKind};
use symphh_engine::library::{Locator, Track, TrackKey};
use symphh_engine::sources::groups::{Found, Groups, Line};
use symphh_engine::together::{Group, Here, Notice, Offer, Sound, Step, Together, WATCHES, Way, fit, no_room, strange};

use super::{Session, Sleep};
use super::along::{Kept, shortened};
use crate::deck::Said;

/// How often a server is asked which groups there are: now and then, for the
/// button on Home, and while the list is open.
const NOW_AND_THEN: Duration = Duration::from_secs(20);
const WHILE_LOOKED_AT: Duration = Duration::from_secs(3);
/// One where this account may not see them, or that did not answer twice.
const MAY_NOT: Duration = Duration::from_secs(5 * 60);
const OUT_OF_REACH: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Circle {
    servers: HashMap<String, Server>,
    /// The list of groups is open.
    looked_at: bool,
    /// The app is not on the screen.
    away: bool,
    member: Option<Member>,
}

/// What is known of the groups on one server.
struct Server {
    /// As it was then: a source whose address was changed is another server.
    kind: SourceKind,
    asked: Instant,
    busy: bool,
    /// Ask again as soon as may be.
    at_once: bool,
    failed: u32,
    /// The account may have nothing to do with groups.
    may_not: bool,
    ask: Option<Arc<Groups>>,
    groups: Vec<Group>,
}

/// Being in a group, or on the way into one.
struct Member {
    /// When the way in began, to tell it from another.
    began: Instant,
    source_id: String,
    it: Together,
    /// Nothing until the line has been opened, which is done elsewhere.
    line: Option<Line>,
    /// One's own queue, once the group's has taken its place.
    kept: Option<Kept>,
    /// What `Together::rev` was for the queue as it is shown.
    shown: Option<u64>,
    /// The entry whose song was last put on, and whether it has run out.
    entry: Option<String>,
    over: bool,
    /// Songs that are not in the library here, and which were looked up.
    strangers: HashMap<String, Track>,
    looked_up: HashSet<String>,
}

/// What can be said of the groups when there is none to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoGroups {
    Asking,
    MayNot,
    OutOfReach,
    None,
}

impl Circle {
    pub(super) fn kept(&self) -> Option<&Kept> {
        self.member.as_ref()?.kept.as_ref()
    }

    pub(super) fn kept_mut(&mut self) -> Option<&mut Kept> {
        self.member.as_mut()?.kept.as_mut()
    }

    fn is_due(&self, source: &SourceConfig, now: Instant) -> bool {
        if self.away {
            return false;
        }
        let Some(server) = self.servers.get(&source.id).filter(|server| server.kind == source.kind) else { return true };
        let every = match server {
            _ if server.at_once => Duration::ZERO,
            _ if server.may_not => MAY_NOT,
            _ if server.failed > 1 => OUT_OF_REACH,
            _ if self.looked_at => WHILE_LOOKED_AT,
            _ => NOW_AND_THEN,
        };
        !server.busy && now.saturating_duration_since(server.asked) >= every
    }

    fn ask_at_once(&mut self) {
        for server in self.servers.values_mut().filter(|server| !server.may_not) {
            server.at_once = true;
        }
    }

    pub(super) fn went_away(&mut self) {
        self.away = true;
    }

    /// The app is on the screen again. The phone may have had it asleep, and
    /// the server has let go of whoever it did not hear of for a minute.
    pub(super) fn looked_at_again(&mut self) {
        self.away = false;
        self.ask_at_once();
        if let Some(line) = self.member.as_ref().and_then(|member| member.line.as_ref()) {
            line.look_alive();
        }
    }

    pub(super) fn look(&mut self, on: bool) {
        self.looked_at = on;
        if on {
            self.ask_at_once();
        }
    }

    /// The app is about to be gone.
    pub(super) fn close(&mut self) {
        if let Some(line) = self.member.take().and_then(|member| member.line) {
            line.leave();
        }
    }
}

/// What the sound here is doing, as `Together` wants to know it.
fn sound(loading: bool, over: bool, on_deck: bool, playing: bool, said: Option<&Said>) -> Sound {
    match said {
        _ if loading => Sound::Coming,
        _ if over => Sound::Over,
        _ if !on_deck => Sound::Nothing,
        // It has yet to do what it was told.
        None => Sound::Coming,
        // `follow_sound` sees to that first.
        Some(said) if said.finished && playing => Sound::Playing,
        Some(said) if playing => if said.waiting { Sound::Coming } else { Sound::Playing },
        Some(said) => if said.ready { Sound::Paused } else { Sound::Coming },
    }
}

impl Session {
    // ---- Which groups there are ----------------------------------------

    /// The source of the group one is in or on the way into.
    pub(super) fn group_source(&self) -> Option<&str> {
        self.circle.member.as_ref().map(|member| member.source_id.as_str())
    }

    /// The sources that are shown and have groups, and that of one's own group.
    fn with_groups(&self) -> impl Iterator<Item = &SourceConfig> {
        let own = self.group_source();
        self.sources.iter().filter(move |source| {
            matches!(source.kind, SourceKind::Jellyfin { .. }) && (self.is_shown(&source.id) || own == Some(source.id.as_str()))
        })
    }

    /// Whether there can be groups, or one is in one.
    pub fn has_groups(&self) -> bool {
        self.with_groups().next().is_some()
    }

    /// The groups on the servers that are shown, and the one one is in, by name.
    pub fn groups(&self) -> Vec<&Group> {
        let servers = self.circle.servers.iter();
        let listed = servers.flat_map(|(source, server)| server.groups.iter().map(move |group| (source, group)));
        let mut groups: Vec<&Group> =
            listed.filter(|(source, group)| self.is_shown(source) || self.is_in(group)).map(|(_, group)| group).collect();
        groups.sort_by_key(|group| (group.name.to_lowercase(), group.id.as_str()));
        groups
    }

    pub fn no_groups(&self) -> NoGroups {
        let on = |source: &SourceConfig| self.circle.servers.get(&source.id);
        let known: Vec<Option<&Server>> = self.with_groups().map(on).collect();
        let all = |is: fn(&Server) -> bool| !known.is_empty() && known.iter().all(|server| server.is_some_and(is));
        match () {
            _ if all(|server| server.may_not) => NoGroups::MayNot,
            _ if all(|server| server.failed > 1) => NoGroups::OutOfReach,
            _ if known.iter().any(|server| server.is_none_or(|server| server.ask.is_none() && !server.may_not)) => NoGroups::Asking,
            _ => NoGroups::None,
        }
    }

    /// Ask the servers whose turn it is which groups there are.
    pub(super) fn ask_for_groups(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let due: Vec<SourceConfig> = self
            .sources_asked()
            .filter(|source| matches!(source.kind, SourceKind::Jellyfin { .. }) && self.circle.is_due(source, now))
            .cloned()
            .collect();
        for source in due {
            let before = self.circle.servers.remove(&source.id).filter(|server| server.kind == source.kind);
            let (ask, failed, may_not, groups) =
                before.map_or((None, 0, false, Vec::new()), |server| (server.ask, server.failed, server.may_not, server.groups));
            let server =
                Server { kind: source.kind.clone(), asked: now, busy: true, at_once: false, failed, may_not, ask: ask.clone(), groups };
            self.circle.servers.insert(source.id.clone(), server);
            let id = source.id.clone();
            let asking = cx.background_executor().spawn(async move {
                let ask = match ask {
                    Some(ask) => ask,
                    None => match Groups::on(&source)? {
                        Some(groups) => Arc::new(groups),
                        None => return Ok(None),
                    },
                };
                let groups = ask.list()?;
                anyhow::Ok(groups.map(|groups| (ask, groups)))
            });
            cx.spawn(async move |this, cx| {
                let answer = asking.await;
                this.update(cx, |this, cx| this.told_of_groups(&id, now, answer, cx)).ok();
            })
            .detach();
        }
    }

    fn told_of_groups(
        &mut self,
        source: &str,
        when: Instant,
        answer: anyhow::Result<Option<(Arc<Groups>, Vec<Group>)>>,
        cx: &mut Context<Self>,
    ) {
        // The source was changed while it was asked.
        let Some(server) = self.circle.servers.get_mut(source).filter(|server| server.asked == when) else { return };
        server.busy = false;
        let before = (std::mem::take(&mut server.groups), server.may_not, server.failed);
        match answer {
            Ok(Some((ask, groups))) => {
                (server.ask, server.groups, server.failed, server.may_not) = (Some(ask), groups, 0, false);
                if let Some(member) = self.circle.member.as_mut().filter(|member| member.source_id == source) {
                    member.it.seen(&server.groups);
                }
            }
            Ok(None) => (server.may_not, server.failed) = (true, 0),
            Err(err) => {
                server.failed += 1;
                if server.failed == 1 {
                    log::warn!("asking a server for its groups: {err:#}");
                    server.groups.clone_from(&before.0);
                }
            }
        }
        if before != (server.groups.clone(), server.may_not, server.failed) || self.circle.looked_at {
            cx.notify();
        }
    }

    // ---- In and out ----------------------------------------------------

    /// The group one is in, once its queue has taken the place of one's own.
    pub fn group(&self) -> Option<&Together> {
        self.circle.member.as_ref().filter(|member| member.kept.is_some()).map(|member| &member.it)
    }

    fn group_mut(&mut self) -> Option<&mut Together> {
        self.circle.member.as_mut().filter(|member| member.kept.is_some()).map(|member| &mut member.it)
    }

    pub(super) fn shares(&self) -> bool {
        self.circle.kept().is_some()
    }

    /// Whether one is in this group, or on the way into it.
    pub fn is_in(&self, group: &Group) -> bool {
        self.circle.member.as_ref().is_some_and(|member| {
            member.source_id == group.source_id && member.it.group().is_some_and(|own| own.id == group.id)
        })
    }

    /// Whether the way into a group is under way.
    pub fn is_joining(&self) -> bool {
        self.circle.member.as_ref().is_some_and(|member| member.kept.is_none())
    }

    pub fn join_group(&mut self, group: &Group, cx: &mut Context<Self>) {
        if !self.is_in(group) {
            self.go_in(&group.source_id, Way::Join(group.id.clone()), cx);
        }
    }

    /// Start a group with one's own queue, on the server that the playing song
    /// is from, or else the first that is shown.
    pub fn start_group(&mut self, cx: &mut Context<Self>) {
        let jellyfin = |source: &&SourceConfig| matches!(source.kind, SourceKind::Jellyfin { .. });
        // Of what others have chosen nothing is one's own to share.
        self.leave_group(cx);
        self.leave_along(cx);
        let on = self.current().and_then(|track| self.source(&track.source_id)).filter(jellyfin);
        let Some(source) = on.or_else(|| self.shown_sources().find(jellyfin)) else { return };
        let SourceKind::Jellyfin { username, .. } = &source.kind else { return };
        let (id, name) = (source.id.clone(), format!("{username}'s group"));
        let place = Duration::from_secs_f32(self.position().max(0.));
        let offer = Offer::of(&self.queue, self.at, place, &id);
        if let Some(said) = offer.left_out() {
            self.say(said, cx);
        }
        self.go_in(&id, Way::Start { name, offer }, cx);
    }

    fn go_in(&mut self, source: &str, way: Way, cx: &mut Context<Self>) {
        let Some(source) = self.source(source).cloned() else { return };
        let SourceKind::Jellyfin { username, .. } = &source.kind else { return };
        // From one group to another: one's own queue is back in between.
        self.leave_group(cx);
        self.leave_along(cx);
        let began = Instant::now();
        self.circle.member = Some(Member {
            began,
            source_id: source.id.clone(),
            it: Together::new(username, way, began),
            line: None,
            kept: None,
            shown: None,
            entry: None,
            over: false,
            strangers: HashMap::new(),
            looked_up: HashSet::new(),
        });
        let opening = cx.background_executor().spawn(async move { Line::open(&source) });
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            this.update(cx, |this, cx| {
                // Given up meanwhile, or another one: the line goes with this.
                let Some(member) = this.circle.member.as_mut().filter(|member| member.began == began) else { return };
                match opened {
                    Ok(line) => member.line = Some(line),
                    Err(err) => {
                        this.circle.member = None;
                        this.say(super::plainly(&format!("{err:#}")), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Leave the group. One's own queue is back, paused where it was.
    pub fn leave_group(&mut self, cx: &mut Context<Self>) {
        // What was said of its film is of no interest any more.
        self.notice.take_if(|notice| notice.text.starts_with(WATCHES));
        let Some(member) = self.circle.member.take() else { return };
        if let Some(line) = member.line {
            line.leave();
        }
        self.circle.ask_at_once();
        cx.notify();
        let Some(kept) = member.kept else { return };
        self.stop();
        self.apply_speed();
        self.take_back(kept, cx);
    }

    /// The group is over, or cannot be had.
    fn group_ended(&mut self, cx: &mut Context<Self>) {
        let Some(member) = &self.circle.member else { return };
        let why = member.it.end().map_or("", |end| end.text());
        let was_in = member.kept.is_some();
        self.leave_group(cx);
        let back = if was_in && !self.queue.is_empty() { " Your own queue is back." } else { "" };
        self.say(format!("{why}{back}"), cx);
    }

    /// The group's queue takes the place of one's own.
    fn enter(&mut self, cx: &mut Context<Self>) {
        let (elapsed, at, rev) = (self.position(), self.at, self.queue_rev);
        self.stop();
        let kept = Kept { elapsed, at, queue: std::mem::take(&mut self.queue), rev };
        self.at = 0;
        self.queue_rev += 1;
        self.resume_at = None;
        // Nobody passes songs by: the first is fetched right away.
        self.put_on_at = None;
        let Some(member) = &mut self.circle.member else { return };
        member.kept = Some(kept);
        let empty = member.it.queue().is_empty();
        self.apply_speed();
        self.circle.ask_at_once();
        if empty {
            self.publish();
            self.say("Nothing is in the group's queue yet. Play a song to begin.", cx);
        }
    }

    // ---- In it -----------------------------------------------------------

    /// Do here what the group does. Called ten times a second, and whenever
    /// something is asked of it.
    pub(super) fn keep_together(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(member) = &mut self.circle.member else { return };
        let was = (member.it.is_going(), member.it.sits_out(), member.it.is_lost(), member.it.who());
        while let Some(news) = member.line.as_ref().and_then(Line::next) {
            member.it.hear(news, now);
        }
        if member.kept.is_none() && member.it.is_settled() {
            self.enter(cx);
        }
        self.show_shared(cx);
        self.turn_to_video(cx);
        let here = self.here();
        let Some(member) = &mut self.circle.member else { return };
        let step = member.it.step(&here, now);
        let (asks, notices) = (if member.line.is_some() { member.it.asks() } else { Vec::new() }, member.it.notices());
        if let Some(line) = &member.line {
            for ask in asks {
                log::debug!("asked of the group: {ask:?}");
                line.tell(ask);
            }
        }
        if was != (member.it.is_going(), member.it.sits_out(), member.it.is_lost(), member.it.who()) {
            self.publish();
            cx.notify();
        }
        for notice in notices {
            if matches!(notice, Notice::Came(_) | Notice::Went(_)) {
                self.circle.ask_at_once();
            }
            self.say(notice.text(), cx);
        }
        self.carry_out(step, cx);
    }

    /// The group has come to a video: what was of the song before it goes.
    fn turn_to_video(&mut self, cx: &mut Context<Self>) {
        let Some(member) = self.circle.member.as_mut().filter(|member| member.kept.is_some() && member.it.watches()) else {
            return;
        };
        let entry = member.it.entry().map(|entry| entry.id.clone());
        if member.entry == entry {
            return;
        }
        (member.entry, member.over) = (entry, false);
        self.stop();
        self.begin_song(cx);
        self.publish();
    }

    /// Whether the group is at a video, which is not played here.
    pub fn watches(&self) -> bool {
        self.group().is_some_and(Together::watches)
    }

    /// Whether the group's video runs, and the song after it is to play here.
    pub(super) fn sits_out(&self) -> bool {
        self.group().is_some_and(Together::sits_out)
    }

    fn here(&self) -> Here {
        let member = self.circle.member.as_ref();
        let said = self.deck.said();
        let position = Duration::from_secs_f32(self.position().max(0.));
        let heard = said.as_ref().filter(|said| self.playing && !self.loading && !said.finished).map(Said::heard);
        Here {
            entry: member.and_then(|member| member.entry.clone()),
            at: heard.unwrap_or(position),
            sound: sound(self.loading, member.is_some_and(|member| member.over), self.on_deck, self.playing, said.as_ref()),
            length: if self.shares() { Duration::from_secs_f32(self.length()) } else { Duration::ZERO },
        }
    }

    fn carry_out(&mut self, step: Step, cx: &mut Context<Self>) {
        if step != Step::Keep {
            log::info!("in the group: {step:?}");
        }
        match step {
            Step::Keep => return,
            Step::Leave => return self.group_ended(cx),
            Step::Load(place) => {
                let Some(member) = &mut self.circle.member else { return };
                member.entry = member.it.entry().map(|entry| entry.id.clone());
                member.over = false;
                self.start_current(Some(place.as_secs_f32()), cx);
                return;
            }
            Step::Hold(place) => {
                let (was, going) = (std::mem::take(&mut self.playing), self.is_going());
                self.elapsed = place.as_secs_f32();
                self.deck.hold(place, going);
                if was {
                    self.tell_paused(true);
                }
            }
            Step::Start { from, at } => {
                self.elapsed = from.as_secs_f32();
                self.deck.start_at(from, at);
                self.playing = true;
                match &mut self.listening {
                    Some(listening) => {
                        listening.moved_to(from);
                        self.tell_paused(false);
                    }
                    None => self.song_started(),
                }
            }
            Step::Rest => {
                let over = self.circle.member.as_ref().is_some_and(|member| member.over);
                let elapsed = if over { self.length() } else { 0. };
                self.stop();
                self.elapsed = elapsed;
                if let Some(member) = &mut self.circle.member {
                    member.over = false;
                }
            }
        }
        self.publish();
        cx.notify();
    }

    /// The group's song ran out here. Where it goes from there is the
    /// server's to say.
    pub(super) fn song_over_together(&mut self, cx: &mut Context<Self>) {
        let length = self.length();
        self.stop();
        self.elapsed = length;
        // Or the phone could put the app to sleep before the next.
        self.deck.wait_for_song();
        if let Some(member) = &mut self.circle.member {
            member.over = true;
        }
        if self.sleep == Sleep::AfterSong {
            self.sleep = Sleep::Never;
            self.rest_together();
        }
        self.publish();
        cx.notify();
    }

    /// Have the group's queue be the one that is shown.
    fn show_shared(&mut self, cx: &mut Context<Self>) {
        let Some(member) = self.circle.member.as_ref().filter(|member| member.kept.is_some()) else { return };
        if member.shown == Some(member.it.rev()) {
            return;
        }
        let (rev, at, source) = (member.it.rev(), member.it.at(), member.source_id.clone());
        let ids: Vec<String> = member.it.queue().iter().map(|entry| entry.song.clone()).collect();
        self.recall_strangers(&source, &ids);
        self.queue = ids.iter().map(|id| self.shared_song(&source, id)).collect();
        // None is on in an empty queue only, or for the moment of a change.
        self.at = at.unwrap_or(0);
        self.queue_rev += 1;
        if let Some(member) = &mut self.circle.member {
            member.shown = Some(rev);
        }
        self.look_up(&source, ids, cx);
        self.plan_next(cx);
        cx.notify();
    }

    /// A song of the group's, as the library here has it.
    fn shared_song(&self, source: &str, id: &str) -> Track {
        let key = TrackKey { source_id: source.to_string(), locator: Locator::Jellyfin(id.to_string()) };
        if let Some(&place) = self.library.by_key.get(&key) {
            let mut track = self.library.tracks[place].clone();
            track.cover = self.library.cover_of(place).cloned();
            return track;
        }
        let known = self.circle.member.as_ref().and_then(|member| member.strangers.get(id));
        known.cloned().unwrap_or_else(|| Track {
            source_id: key.source_id,
            locator: key.locator,
            title: "A song that is not in your library".into(),
            artist: String::new(),
            album: String::new(),
            album_artist: String::new(),
            disc: 1,
            number: 0,
            secs: 0,
            added: 0,
            cover: None,
            cover_id: None,
            bitrate: None,
            format: None,
            bit_depth: None,
            sample_rate: None,
            gain_track: None,
            gain_album: None,
            year: None,
        })
    }

    /// Songs that the library here does not have while another source is shown
    /// are known all the same.
    fn recall_strangers(&mut self, source: &str, ids: &[String]) {
        if self.is_shown(source) {
            return;
        }
        let Some(member) = &mut self.circle.member else { return };
        let new: HashSet<&String> = ids.iter().filter(|id| !member.strangers.contains_key(*id)).collect();
        if new.is_empty() {
            return;
        }
        let known = self.synced.get(source).into_iter().flatten().filter_map(|song| match &song.locator {
            Locator::Jellyfin(id) if new.contains(id) => Some((id.clone(), song.clone())),
            _ => None,
        });
        member.strangers.extend(known);
    }

    /// Ask the server about songs of the queue that are not known here: new
    /// ones, or from a library that is left out.
    fn look_up(&mut self, source: &str, ids: Vec<String>, cx: &mut Context<Self>) {
        let by_key = &self.library.by_key;
        let here = |id: &String| {
            by_key.contains_key(&TrackKey { source_id: source.to_string(), locator: Locator::Jellyfin(id.clone()) })
        };
        let Some(member) = &mut self.circle.member else { return };
        let known = |member: &Member, id: &String| here(id) || member.strangers.contains_key(id);
        let missing: Vec<String> = ids.into_iter().filter(|id| !known(member, id) && member.looked_up.insert(id.clone())).collect();
        if missing.is_empty() {
            return;
        }
        member.it.looks_up(&missing);
        let Some(source) = self.source(source).cloned() else { return };
        let asked = missing.clone();
        let asking = cx.background_executor().spawn(async move {
            anyhow::Ok(Groups::on(&source)?.map_or_else(Vec::new, |groups| groups.look_up(&missing)))
        });
        cx.spawn(async move |this, cx| {
            let found = asking.await;
            this.update(cx, |this, cx| {
                let Some(member) = &mut this.circle.member else { return };
                let found = found.unwrap_or_else(|err| {
                    log::warn!("looking up songs of the group: {err:#}");
                    Vec::new()
                });
                let mut videos = Vec::new();
                for found in found {
                    let (Found::Song(track) | Found::Video(track)) = &found;
                    let Locator::Jellyfin(id) = track.locator.clone() else { continue };
                    if matches!(found, Found::Video(_)) {
                        videos.push(id.clone());
                    }
                    member.strangers.insert(id, track.clone());
                }
                member.it.known(&asked, videos);
                member.shown = None;
                this.show_shared(cx);
            })
            .ok();
        })
        .detach();
    }

    // ---- What is asked of the group --------------------------------------

    /// Ask something of the group, if one is in one. False where not.
    pub(super) fn ask_group(&mut self, cx: &mut Context<Self>, what: impl FnOnce(&mut Together, Instant)) -> bool {
        let Some(group) = self.group_mut() else { return false };
        what(group, Instant::now());
        self.keep_together(cx);
        cx.notify();
        true
    }

    /// Put songs of the library into the group's queue: to play at once, next
    /// or at the end. Only those of its server can be.
    pub(super) fn give_group(&mut self, places: &[usize], now: bool, next: bool, cx: &mut Context<Self>) -> bool {
        let Some(source) = self.circle.member.as_ref().filter(|_| self.shares()).map(|member| member.source_id.clone()) else {
            return false;
        };
        let songs = places.iter().filter_map(|&place| self.library.tracks.get(place));
        let (songs, left) = fit(songs, &source);
        let said = strange(left, places.len());
        let mut full = None;
        self.ask_group(cx, |group, when| {
            full = if now { group.play_now(songs, when) } else { group.add(songs, next, when) };
        });
        if let Some(said) = full.map(no_room).or(said) {
            self.say(said, cx);
        }
        true
    }

    /// Be silent here while the others play on: the sound was taken away, or
    /// it is time to sleep.
    pub(super) fn rest_together(&mut self) -> bool {
        let Some(group) = self.group_mut() else { return false };
        group.rest();
        true
    }

    /// And be with them again, whatever they do.
    pub(super) fn come_back_together(&mut self) -> bool {
        let Some(group) = self.group_mut() else { return false };
        group.come_back();
        true
    }

    /// What the group is called, where there is little room.
    pub fn group_name(&self, most: usize) -> Option<String> {
        let group = self.group()?;
        Some(if group.is_lost() { "Reconnecting…".into() } else { shortened(&group.group()?.name, most) })
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Circle, Duration, Instant, Said, Server, Sound, SourceConfig, SourceKind, sound};

    #[test]
    fn a_server_is_asked_for_its_groups_as_often_as_they_are_looked_at() {
        let now = Instant::now();
        let kind = |url: &str| SourceKind::Jellyfin { url: url.into(), username: "me".into(), user_id: "u".into() };
        let home = SourceConfig::new("home".into(), kind("https://a.example"));
        let mut circle = Circle::default();
        assert!(circle.is_due(&home, now), "never asked");
        let server = || Server {
            kind: kind("https://a.example"),
            asked: now,
            busy: false,
            at_once: false,
            failed: 0,
            may_not: false,
            ask: None,
            groups: Vec::new(),
        };
        circle.servers.insert("home".into(), server());
        let every = |circle: &Circle| (0..1000).find(|secs| circle.is_due(&home, now + Duration::from_secs(*secs)));
        assert_eq!(every(&circle), Some(20));
        circle.look(true);
        assert_eq!(every(&circle), Some(0), "whoever opens the list does not want to wait");
        circle.servers.insert("home".into(), server());
        assert_eq!(every(&circle), Some(3));
        circle.look(false);
        circle.servers.insert("home".into(), Server { failed: 2, ..server() });
        assert_eq!(every(&circle), Some(60));
        circle.servers.insert("home".into(), Server { may_not: true, ..server() });
        circle.ask_at_once();
        assert_eq!(every(&circle), Some(300));
        circle.servers.insert("home".into(), Server { busy: true, ..server() });
        assert_eq!(every(&circle), None);
        circle.servers.insert("home".into(), server());
        circle.went_away();
        assert_eq!(every(&circle), None, "nobody looks");
        circle.looked_at_again();
        assert_eq!(every(&circle), Some(0));
        let moved = SourceConfig::new("home".into(), kind("https://b.example"));
        assert!(circle.is_due(&moved, now), "another server by now");
    }

    #[test]
    fn a_song_is_here_once_there_is_enough_of_it() {
        let said = |finished, waiting, ready| {
            let mut said = Said::nothing();
            (said.finished, said.waiting, said.ready) = (finished, waiting, ready);
            said
        };
        let of = |loading, over, on_deck, playing, said: Option<Said>| sound(loading, over, on_deck, playing, said.as_ref());
        assert_eq!(of(true, false, false, false, Some(said(true, false, false))), Sound::Coming);
        assert_eq!(of(false, true, false, false, Some(said(true, false, false))), Sound::Over);
        assert_eq!(of(false, false, false, false, Some(said(true, false, false))), Sound::Nothing);
        assert_eq!(of(false, false, true, false, None), Sound::Coming, "it is still told");
        assert_eq!(of(false, false, true, false, Some(said(false, false, false))), Sound::Coming);
        assert_eq!(of(false, false, true, false, Some(said(false, false, true))), Sound::Paused);
        assert_eq!(of(false, false, true, true, Some(said(false, false, true))), Sound::Playing);
        assert_eq!(of(false, false, true, true, Some(said(false, true, false))), Sound::Coming);
    }
}

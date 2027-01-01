//! The iPhone's side of it.
//!
//! cpal watches the same audio session for the output it has open: it stops
//! the output when an interruption begins, starts it again when one ends with
//! leave to go on, and passes the rest on to the engine. Nothing here touches
//! the output. It tells the app what happened, which cpal does not.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    ptr::NonNull,
    time::Instant,
};

use block2::RcBlock;
use futures::channel::{mpsc::UnboundedSender, oneshot};
use objc2::{AnyThread as _, MainThreadMarker, msg_send, rc::Retained, runtime::AnyObject};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryPlayback, AVAudioSessionInterruptionNotification,
    AVAudioSessionInterruptionOptionKey, AVAudioSessionInterruptionOptions, AVAudioSessionInterruptionReason,
    AVAudioSessionInterruptionReasonKey, AVAudioSessionInterruptionType, AVAudioSessionInterruptionTypeKey,
    AVAudioSessionMediaServicesWereResetNotification, AVAudioSessionRouteChangeNotification,
    AVAudioSessionRouteChangeReason, AVAudioSessionRouteChangeReasonKey,
};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSData, NSDictionary, NSNotification, NSNotificationCenter, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle, MPMediaItemPropertyArtist,
    MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
    MPNowPlayingInfoPropertyDefaultPlaybackRate, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent,
    MPRemoteCommandHandlerStatus,
};
use objc2_ui_kit::{UIApplication, UIImage};

use super::{Event, Manners, NowPlaying};

pub fn start(events: UnboundedSender<Event>) {
    take_buttons(&events);
    watch_sound(events);
}

/// Answer the buttons and the position bar of the lock screen, Control Centre
/// and headphones.
fn take_buttons(events: &UnboundedSender<Event>) {
    let answer = |command: &MPRemoteCommand, meaning: fn(&MPRemoteCommandEvent) -> Option<Event>| {
        let events = events.clone();
        let handler = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
            // SAFETY: the system hands over an event that lives at least as
            // long as this call.
            if let Some(event) = meaning(unsafe { event.as_ref() }) {
                // Fails only once the app has let go of the other end.
                let _ = events.unbounded_send(event);
            }
            MPRemoteCommandHandlerStatus::Success
        });
        // SAFETY: the handler takes and gives what the system expects, and
        // holds nothing but a sender, which any thread may use.
        let target = unsafe {
            command.setEnabled(true);
            command.addTargetWithHandler(&handler)
        };
        // Stands for the handler, which is to be there as long as the app.
        // Apple does not say that the command holds on to it.
        std::mem::forget(target);
    };

    // SAFETY: the one command centre of the app and its commands, which the
    // system makes and keeps.
    unsafe {
        let centre = MPRemoteCommandCenter::sharedCommandCenter();
        answer(&centre.playCommand(), |_| Some(Event::Play));
        answer(&centre.pauseCommand(), |_| Some(Event::Pause));
        answer(&centre.togglePlayPauseCommand(), |_| Some(Event::Toggle));
        answer(&centre.nextTrackCommand(), |_| Some(Event::Next));
        answer(&centre.previousTrackCommand(), |_| Some(Event::Previous));
        answer(&centre.changePlaybackPositionCommand(), |event| {
            let to = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>()?;
            Some(Event::SeekTo(to.positionTime() as f32))
        });
        // The lock screen has room for one pair of buttons beside play, and
        // with these on it may show them in place of next and previous.
        centre.skipForwardCommand().setEnabled(false);
        centre.skipBackwardCommand().setEnabled(false);
        centre.seekForwardCommand().setEnabled(false);
        centre.seekBackwardCommand().setEnabled(false);
    }
}

/// Hear of calls, of headphones and of the system's audio starting afresh.
fn watch_sound(events: UnboundedSender<Event>) {
    // SAFETY: names the system defines, all of them there since iOS 6.
    let (interruption, route, reset) = unsafe {
        (
            AVAudioSessionInterruptionNotification,
            AVAudioSessionRouteChangeNotification,
            AVAudioSessionMediaServicesWereResetNotification,
        )
    };
    let send = {
        let events = events.clone();
        move |event| {
            log::info!("the phone's sound: {event:?}");
            let _ = events.unbounded_send(event);
        }
    };
    let on_interruption = send.clone();
    observe(interruption, move |told| {
        if let Some(event) = interruption_event(told) {
            on_interruption(event);
        }
    });
    let on_route = send.clone();
    observe(route, move |told| {
        if let Some(event) = route_event(told) {
            on_route(event);
        }
    });
    observe(reset, move |_| send(Event::OutputChanged));
}

/// Have `heard` called at every notification of this name, on whichever thread
/// the system sends it from, for as long as the app runs.
fn observe(name: Option<&NSString>, heard: impl Fn(&NSNotification) + Send + Sync + 'static) {
    let Some(name) = name else { return };
    let block = RcBlock::new(move |told: NonNull<NSNotification>| {
        // SAFETY: the system hands over a notification that lives at least as
        // long as this call.
        heard(unsafe { told.as_ref() });
    });
    // SAFETY: no object and no queue are named, and `heard` may be called
    // from any thread, as its bounds say.
    //
    // What this returns is for taking the observer away again, which is never
    // done. The centre keeps the observer, and the observer keeps the block.
    let _ = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    };
}

fn interruption_event(told: &NSNotification) -> Option<Event> {
    // SAFETY: names the system defines, the youngest there since iOS 14.5.
    let (kind, reason, options) = unsafe {
        (AVAudioSessionInterruptionTypeKey, AVAudioSessionInterruptionReasonKey, AVAudioSessionInterruptionOptionKey)
    };
    if AVAudioSessionInterruptionType(number(told, kind)?) == AVAudioSessionInterruptionType::Began {
        // Since iOS 17 pulled headphones interrupt the app whose song the lock
        // screen shows. No end follows, so it must not look like a call, after
        // which the music goes on.
        let pulled = number(told, reason).map(AVAudioSessionInterruptionReason)
            == Some(AVAudioSessionInterruptionReason::RouteDisconnected);
        return Some(if pulled { Event::OutputGone } else { Event::InterruptionBegan });
    }
    let options = AVAudioSessionInterruptionOptions(number(told, options).unwrap_or(0));
    Some(Event::InterruptionEnded { resume: options.contains(AVAudioSessionInterruptionOptions::ShouldResume) })
}

/// Only something taken away matters. When headphones are put in, or the sound
/// is sent to a loudspeaker, the open output goes along by itself. And the
/// system also tells of changes the app made, such as setting the category:
/// opening the output at each of those would never end.
fn route_event(told: &NSNotification) -> Option<Event> {
    // SAFETY: a name the system defines.
    let reason = AVAudioSessionRouteChangeReason(number(told, unsafe { AVAudioSessionRouteChangeReasonKey })?);
    log::info!("the sound's way out changed, reason {}", reason.0);
    (reason == AVAudioSessionRouteChangeReason::OldDeviceUnavailable).then_some(Event::OutputGone)
}

/// The number a notification carries under this name.
fn number(told: &NSNotification, name: Option<&NSString>) -> Option<usize> {
    let value = told.userInfo()?.objectForKey(name?)?;
    Some(value.downcast::<NSNumber>().ok()?.as_usize())
}

pub fn prepare_sound() -> Result<(), String> {
    // SAFETY: the shared session is the process's one audio session, made by
    // the system, and may be used from any thread; the category is a constant
    // of the system's.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let playback = AVAudioSessionCategoryPlayback.ok_or("the system has no playback category")?;
        session.setCategory_error(playback).map_err(|error| format!("setting the category: {error:?}"))?;
        session.setActive_error(true).map_err(|error| format!("making the session active: {error:?}"))?;
    }
    Ok(())
}

/// Not looked at yet: `Event::Headphones` is never sent here.
pub fn headphones() -> Option<String> {
    None
}

/// Not offered yet, see `HAS_MORE`.
pub fn save_text(_: &str, _: String) -> oneshot::Receiver<bool> {
    oneshot::channel().1
}

pub fn open_text() -> oneshot::Receiver<Option<String>> {
    oneshot::channel().1
}

/// GPUI takes the scale from the screen here.
pub fn set_scale(_: f32) {}

/// The system settles that here, see `HAS_MORE`.
pub fn set_manners(_: Manners) {}

pub fn volume() -> Option<String> {
    None
}

pub fn keep_awake(on: bool) {
    match MainThreadMarker::new() {
        Some(main) => UIApplication::sharedApplication(main).setIdleTimerDisabled(on),
        None => log::warn!("the screen can be kept awake from the main thread only"),
    }
}

pub fn light_clock(light: bool) {
    use gpui_platform_ios::StatusBarContentStyle::{Dark, Light};
    gpui_platform_ios::ios::set_status_bar_style(if light { Light } else { Dark });
}

pub fn on_back(_: impl FnMut() -> bool + 'static) {}

/// Nothing to ask: the music is in the app's own folder.
pub fn ask_for_music() -> Option<oneshot::Receiver<bool>> {
    None
}

/// How far the lock screen's count, in seconds, may be from the song before it
/// is put right.
const DRIFT: f32 = 0.5;

thread_local! {
    /// What the lock screen shows, known on the main thread only.
    static SHOWN: RefCell<Shown> = RefCell::default();
}

#[derive(Default)]
struct Shown {
    song: Option<Told>,
    /// The last cover's file and picture. `None` for a file that is no picture.
    cover: Option<(PathBuf, Option<Retained<MPMediaItemArtwork>>)>,
}

/// What the system was last told.
struct Told {
    about: About,
    position: f32,
    when: Instant,
}

#[derive(PartialEq)]
struct About {
    title: String,
    artist: String,
    album: String,
    secs: u32,
    /// How fast the position moves: 0 while paused.
    rate: f32,
    speed: f32,
    /// The cover's file, once there is a picture of it.
    cover: Option<PathBuf>,
    led: bool,
}

/// Offer the buttons for other songs and places, or grey them out.
fn offer_moves(on: bool) {
    // SAFETY: the one command centre of the app and its commands, which the
    // system makes and keeps.
    unsafe {
        let centre = MPRemoteCommandCenter::sharedCommandCenter();
        centre.nextTrackCommand().setEnabled(on);
        centre.previousTrackCommand().setEnabled(on);
        centre.changePlaybackPositionCommand().setEnabled(on);
    }
}

pub fn show(now: Option<NowPlaying>) {
    SHOWN.with_borrow_mut(|shown| shown.tell(now));
}

impl Shown {
    fn tell(&mut self, now: Option<NowPlaying>) {
        let Some(now) = now else {
            if let Some(told) = self.song.take() {
                if told.about.led {
                    offer_moves(true);
                }
                // SAFETY: the system's one centre for this app; nothing at all
                // is what clears it.
                unsafe { MPNowPlayingInfoCenter::defaultCenter().setNowPlayingInfo(None) };
            }
            return;
        };
        let picture = now.cover.and_then(|file| self.picture(file));
        let about = About {
            title: now.title.into(),
            artist: now.artist.into(),
            album: now.album.into(),
            secs: now.secs,
            rate: if now.playing { now.speed } else { 0. },
            speed: now.speed,
            cover: now.cover.filter(|_| picture.is_some()).map(Path::to_path_buf),
            led: now.led,
        };
        let known = self.song.as_ref().is_some_and(|told| {
            let counted = told.position + told.when.elapsed().as_secs_f32() * told.about.rate;
            told.about == about && (counted - now.position).abs() < DRIFT
        });
        if known {
            return;
        }
        if self.song.as_ref().is_some_and(|told| told.about.led) != now.led {
            offer_moves(!now.led);
        }

        // The state of play is not among these: Apple's `playbackState` counts
        // on a Mac only. An iPhone goes by the rate, and by whether the app's
        // output is running.
        //
        // SAFETY: names the system defines, all of them there since iOS 8.
        let mut info: Vec<(&NSString, Retained<AnyObject>)> = unsafe {
            vec![
                (MPMediaItemPropertyTitle, NSString::from_str(now.title).into()),
                (MPMediaItemPropertyArtist, NSString::from_str(now.artist).into()),
                (MPMediaItemPropertyAlbumTitle, NSString::from_str(now.album).into()),
                (MPNowPlayingInfoPropertyElapsedPlaybackTime, NSNumber::new_f64(now.position.into()).into()),
                (MPNowPlayingInfoPropertyPlaybackRate, NSNumber::new_f64(about.rate.into()).into()),
                (MPNowPlayingInfoPropertyDefaultPlaybackRate, NSNumber::new_f64(about.speed.into()).into()),
            ]
        };
        if now.secs > 0 {
            // SAFETY: as above.
            info.push((unsafe { MPMediaItemPropertyPlaybackDuration }, NSNumber::new_f64(now.secs.into()).into()));
        }
        if let Some(picture) = picture {
            // SAFETY: as above.
            info.push((unsafe { MPMediaItemPropertyArtwork }, picture.into()));
        }
        let (names, values): (Vec<_>, Vec<_>) = info.into_iter().unzip();
        let info = NSDictionary::from_retained_objects(&names, &values);
        // SAFETY: each name goes with the kind of value Apple gives for it:
        // text, a number, or an artwork.
        unsafe { MPNowPlayingInfoCenter::defaultCenter().setNowPlayingInfo(Some(&info)) };
        self.song = Some(Told { about, position: now.position, when: Instant::now() });
    }

    /// The picture in this file. A song names its cover's file before that has
    /// been fetched, so one that is not there is looked for again next time.
    fn picture(&mut self, file: &Path) -> Option<Retained<MPMediaItemArtwork>> {
        if let Some((_, picture)) = self.cover.as_ref().filter(|(shown, _)| shown == file) {
            return picture.clone();
        }
        let bytes = std::fs::read(file).ok()?;
        let picture = UIImage::imageWithData(&NSData::with_bytes(&bytes)).map(artwork);
        if picture.is_none() {
            log::warn!("the lock screen can't show the cover {}", file.display());
        }
        self.cover = Some((file.to_path_buf(), picture.clone()));
        picture
    }
}

/// A picture as the lock screen takes it.
fn artwork(image: Retained<UIImage>) -> Retained<MPMediaItemArtwork> {
    // SAFETY: the image was made just now and nothing else has it.
    let size = unsafe { image.size() };
    // Asked for a size, it gives the picture as it is, and the system scales
    // it. The block owns the image, so the pointer it returns is good for as
    // long as the artwork that asks. It may be called from any thread, and
    // an image may be read from any.
    let give = RcBlock::new(move |_: CGSize| NonNull::from(&*image));
    // SAFETY: the initialiser takes a size and a block that is given a size
    // and returns an image, and copies the block. The crate has this method
    // for the Mac only, where the image is of another kind.
    unsafe { msg_send![MPMediaItemArtwork::alloc(), initWithBoundsSize: size, requestHandler: &*give] }
}

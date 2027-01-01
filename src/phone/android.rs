//! Android's side of it.
//!
//! What Android keeps for Java is in `android/java`: the class `Phone`, whose
//! methods are called here and which calls `event` back, and the service that
//! keeps the app running behind a dark screen and shows the song there.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
    time::Instant,
};

use futures::channel::{mpsc::UnboundedSender, oneshot};
use jni::{
    Env, EnvUnowned, JavaVM, NativeMethod, jni_sig, jni_str,
    objects::{JClass, JObject, JString, JValue},
    refs::Global,
};

use super::{Ears, Event, Manners, NowPlaying};
use crate::session::Notices;

const PHONE: &str = "io.github.symphhrs.symphh.Phone";

static EVENTS: OnceLock<UnboundedSender<Event>> = OnceLock::new();
/// Who waits to hear whether the app may read the phone's music.
static ASKED: Mutex<Option<oneshot::Sender<bool>>> = Mutex::new(None);
/// Who waits for a file to be picked.
static PICKING: Mutex<Option<Picking>> = Mutex::new(None);

enum Picking {
    Save(oneshot::Sender<bool>),
    Open(oneshot::Sender<Option<String>>),
}

/// What `Phone.show` takes for its buttons.
const CAN_LIKE: i32 = 1;
const LIKED: i32 = 2;
const CAN_SHUFFLE: i32 = 4;
const SHUFFLED: i32 = 8;
const LED: i32 = 16;

/// Run `call` with the class `Phone`, on any thread.
fn phone<T>(call: impl FnOnce(&mut Env<'_>, &JClass<'_>) -> jni::errors::Result<T>) -> Result<T, String> {
    static CLASS: OnceLock<Result<Global<JClass<'static>>, String>> = OnceLock::new();
    let class = CLASS.get_or_init(|| with_java(find_phone)).as_ref().map_err(Clone::clone)?;
    with_java(|env| call(env, class))
}

fn with_java<T>(call: impl FnOnce(&mut Env<'_>) -> jni::errors::Result<T>) -> Result<T, String> {
    // SAFETY: the one Java machine of the process, which the activity's glue
    // has put there before the app starts, and which is there to the end.
    let java = unsafe { JavaVM::from_raw(ndk_context::android_context().vm().cast()) };
    java.attach_current_thread(|env| {
        call(env).inspect_err(|_| {
            // What Java threw is still in the air, and the next call would
            // fail over it. Its own words go to the system's log.
            if env.exception_check() {
                env.exception_describe();
                env.exception_clear();
            }
        })
    })
    .map_err(|error: jni::errors::Error| error.to_string())
}

/// The class, looked up by the app's own loader: the one a thread of Rust's
/// has by itself knows the system's classes only.
fn find_phone(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    // SAFETY: a reference to the application, which the glue holds to the end.
    let app = unsafe { JObject::from_raw(env, ndk_context::android_context().context().cast()) };
    let loader = env.call_method(&app, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
    let name = env.new_string(PHONE)?;
    let class = env
        .call_method(
            &loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&name)],
        )?
        .l()?;
    let class = env.cast_local::<JClass>(class)?;
    // SAFETY: `event` takes what `Phone.event`, a static native method, is
    // declared to: an int and a float. It returns nothing.
    unsafe {
        let method = NativeMethod::from_raw_parts(jni_str!("event"), jni_str!("(IF)V"), event as *const () as *mut _);
        env.register_native_methods(&class, &[method])?;
    }
    env.new_global_ref(class)
}

/// `Phone.event`. The numbers stand in `Phone.java` too. Comes on Java's main
/// thread, which is not GPUI's.
extern "system" fn event(_: EnvUnowned<'_>, _: JClass<'_>, what: i32, value: f32) {
    let event = match what {
        0 => Event::Play,
        1 => Event::Pause,
        2 => Event::Toggle,
        3 => Event::Next,
        4 => Event::Previous,
        5 => Event::SeekTo(value),
        6 => Event::InterruptionBegan,
        7 => Event::InterruptionEnded { resume: true },
        8 => Event::OutputGone,
        9 => {
            if let Some(asked) = ASKED.lock().unwrap_or_else(PoisonError::into_inner).take() {
                let _ = asked.send(value > 0.);
            }
            return;
        }
        10 => Event::Like,
        11 => Event::Shuffle,
        12 => Event::Headphones(match value as i32 {
            1 => Ears::Cable,
            2 => Ears::Bluetooth,
            _ => Ears::None,
        }),
        13 => Event::Metered(value > 0.),
        14 => {
            // Nobody hears it only where the app has let go of the other end.
            match PICKING.lock().unwrap_or_else(PoisonError::into_inner).take() {
                Some(Picking::Save(done)) => drop(done.send(value > 0.)),
                Some(Picking::Open(done)) => drop(done.send(text_of("takeText").filter(|_| value > 0.))),
                None => {}
            }
            return;
        }
        15 => Event::Silent(value > 0.),
        _ => return,
    };
    log::info!("the phone: {event:?}");
    if let Some(events) = EVENTS.get() {
        // Fails only once the app has let go of the other end.
        let _ = events.unbounded_send(event);
    }
}

pub fn start(events: UnboundedSender<Event>) {
    let _ = EVENTS.set(events);
    let listens = phone(|env, class| env.call_static_method(class, jni_str!("listen"), jni_sig!("()V"), &[])?.v());
    if let Err(error) = listens {
        log::error!("the app's Java side can't be reached: {error}");
    }
}

/// What a method of `Phone` that takes nothing and returns a string says.
fn text_of(method: &'static str) -> Option<String> {
    let text = phone(|env, class| {
        let text = env.call_static_method(class, jni::strings::JNIString::from(method), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        if text.is_null() {
            return Ok(None);
        }
        let text = env.cast_local::<JString>(text)?;
        text.try_to_string(env).map(Some)
    });
    text.unwrap_or_else(|error| {
        log::warn!("no answer from {method}: {error}");
        None
    })
}

pub fn headphones() -> Option<String> {
    text_of("headphones")
}

/// One asked for before this one hears that it came to nothing.
fn pick(picking: Picking) {
    *PICKING.lock().unwrap_or_else(PoisonError::into_inner) = Some(picking);
}

pub fn save_text(name: &str, text: String) -> oneshot::Receiver<bool> {
    let (done, answer) = oneshot::channel();
    pick(Picking::Save(done));
    tell("save a file", |env, class| {
        let (name, text) = (env.new_string(name)?, env.new_string(text)?);
        let words = [JValue::Object(&name), JValue::Object(&text)];
        env.call_static_method(class, jni_str!("saveText"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &words)?.v()
    });
    answer
}

pub fn open_text() -> oneshot::Receiver<Option<String>> {
    let (done, answer) = oneshot::channel();
    pick(Picking::Open(done));
    tell("open a file", |env, class| {
        env.call_static_method(class, jni_str!("openText"), jni_sig!("()V"), &[])?.v()
    });
    answer
}

pub fn prepare_sound() -> Result<(), String> {
    let had = phone(|env, class| env.call_static_method(class, jni_str!("takeSound"), jni_sig!("()Z"), &[])?.z())?;
    if had { Ok(()) } else { Err("a call or another app has the sound".into()) }
}

pub fn set_manners(manners: Manners) {
    let notices = match manners.notices {
        Notices::Quieter => 0,
        Notices::Pause => 1,
        Notices::Nothing => 2,
    };
    let how = [JValue::Int(notices), JValue::Bool(manners.mixes), JValue::Bool(manners.tells_silence)];
    tell("say how to get on with other apps", |env, class| {
        env.call_static_method(class, jni_str!("manners"), jni_sig!("(IZZ)V"), &how)?.v()
    });
}

pub fn volume() -> Option<String> {
    text_of("volume")
}

pub fn keep_awake(on: bool) {
    tell("keep the screen awake", |env, class| {
        env.call_static_method(class, jni_str!("keepAwake"), jni_sig!("(Z)V"), &[JValue::Bool(on)])?.v()
    });
}

pub fn light_clock(light: bool) {
    tell("colour the clock", |env, class| {
        env.call_static_method(class, jni_str!("lightClock"), jni_sig!("(Z)V"), &[JValue::Bool(light)])?.v()
    });
}

pub fn set_scale(scale: f32) {
    gpui_platform_android::set_scale(scale);
}

pub fn on_back(handler: impl FnMut() -> bool + 'static) {
    gpui_platform_android::on_back(handler);
}

pub fn ask_for_music() -> Option<oneshot::Receiver<bool>> {
    let may = phone(|env, class| env.call_static_method(class, jni_str!("mayReadMusic"), jni_sig!("()Z"), &[])?.z());
    if may == Ok(true) {
        return None;
    }
    let (asked, answer) = oneshot::channel();
    // One asked before this one hears that its question came to nothing.
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(asked);
    tell("ask for the music", |env, class| {
        env.call_static_method(class, jni_str!("askForMusic"), jni_sig!("()V"), &[])?.v()
    });
    Some(answer)
}

fn tell(what: &str, call: impl FnOnce(&mut Env<'_>, &JClass<'_>) -> jni::errors::Result<()>) {
    if let Err(error) = phone(call) {
        log::warn!("could not {what}: {error}");
    }
}

/// How far the count on the lock screen, in seconds, may be from the song
/// before it is put right.
const DRIFT: f32 = 0.5;

thread_local! {
    /// What the system was last told, known on the main thread only.
    static SHOWN: RefCell<Option<Told>> = const { RefCell::new(None) };
}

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
    going: bool,
    playing: bool,
    speed: f32,
    cover: Option<PathBuf>,
    buttons: i32,
}

/// The buttons there are, and whether each is on.
fn buttons(now: &NowPlaying) -> i32 {
    let bits = |state: Option<bool>, there: i32, on: i32| state.map_or(0, |is| there | if is { on } else { 0 });
    bits(now.liked, CAN_LIKE, LIKED) | bits(now.shuffled, CAN_SHUFFLE, SHUFFLED) | if now.led { LED } else { 0 }
}

impl Told {
    fn position(&self) -> f32 {
        let moved = if self.about.playing { self.when.elapsed().as_secs_f32() * self.about.speed } else { 0. };
        self.position + moved
    }
}

pub fn show(now: Option<NowPlaying>) {
    SHOWN.with_borrow_mut(|shown| {
        let Some(now) = now else {
            if shown.take().is_some() {
                tell("clear the lock screen", |env, class| {
                    env.call_static_method(class, jni_str!("clear"), jni_sig!("()V"), &[])?.v()
                });
            }
            return;
        };
        let about = About {
            title: now.title.into(),
            artist: now.artist.into(),
            album: now.album.into(),
            secs: now.secs,
            going: now.going,
            playing: now.playing,
            speed: now.speed,
            cover: now.cover.map(Path::to_path_buf),
            buttons: buttons(&now),
        };
        let known = |told: &Told| told.about == about && (told.position() - now.position).abs() < DRIFT;
        if shown.as_ref().is_some_and(known) {
            return;
        }
        tell("show the song on the lock screen", |env, class| {
            let [title, artist, album] = [env.new_string(now.title)?, env.new_string(now.artist)?, env.new_string(now.album)?];
            let cover = match now.cover {
                Some(cover) => env.new_string(cover.to_string_lossy())?.into(),
                None => JObject::null(),
            };
            env.call_static_method(
                class,
                jni_str!("show"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JJZZFLjava/lang/String;I)V"),
                &[
                    JValue::Object(&title),
                    JValue::Object(&artist),
                    JValue::Object(&album),
                    JValue::Long(i64::from(now.secs) * 1000),
                    JValue::Long((now.position * 1000.) as i64),
                    JValue::Bool(now.going),
                    JValue::Bool(now.playing),
                    JValue::Float(now.speed),
                    JValue::Object(&cover),
                    JValue::Int(about.buttons),
                ],
            )?
            .v()
        });
        *shown = Some(Told { about, position: now.position, when: Instant::now() });
    });
}

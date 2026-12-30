//! Going back, for an app on GPUI 0.3.0.
//!
//! That version names the back action in its window trait and never sets it, so
//! the app says here what Back does. This file is not in the proposal.

use super::{CallbackSlot, jni::with_activity};
use jni::{jni_sig, jni_str, objects::JValue};

thread_local! {
    static HANDLER: CallbackSlot<Box<dyn FnMut() -> bool>> = CallbackSlot::default();
}

/// What the Back button and gesture do from now on. `handler` runs on the main
/// thread, outside GPUI's own callbacks, and says whether there was anything to
/// go back from. When there was not, the app leaves the screen and runs on.
/// Without a handler Back ends the activity.
pub fn on_back(handler: impl FnMut() -> bool + 'static) {
    HANDLER.with(|slot| slot.set(Box::new(handler)));
}

pub(crate) fn handles_back() -> bool {
    HANDLER.with(CallbackSlot::is_set)
}

/// Run the handler, and put the app behind the others if it has nothing left.
pub(crate) fn ask_to_go_back() {
    let went = HANDLER.with(|slot| slot.with(|handler| handler()));
    if went != Some(false) {
        return;
    }
    let left = with_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("moveTaskToBack"),
            jni_sig!("(Z)Z"),
            &[JValue::Bool(true)],
        )?
        .z()
    });
    if let Err(error) = left {
        log::warn!("the app could not leave the screen: {error:#}");
    }
}

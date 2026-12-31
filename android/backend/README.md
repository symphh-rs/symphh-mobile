# GPUI's Android backend, from an open proposal

GPUI 0.3.0 has no Android backend. This is the one proposed to it in
[zed-industries/gpui#861](https://github.com/zed-industries/gpui/pull/861)
(commit `036fc70`, 24 December 2026) by Fardad Mohammadi, under the Apache
License 2.0. Parts of it come from
[gpui-mobile](https://github.com/itsbalamurali/gpui-mobile) by Balamurali
Pandranki, under that project's Apache-2.0 option. It has not been merged, and
as of the end of 2026 nobody at GPUI has reviewed it.

It was written for a later GPUI than 0.3.0, the one sympHH and GPUI Kit use.
What was changed to fit it to 0.3.0:

- `src/android/platform.rs`: the functions 0.3.0's `Platform` asks for that
  were gone or had other names later (menus, the clipboard, hiding, sleep and
  heat, the keyboard mapper, the background executor), and none that came later.
- `src/android/dispatcher.rs`: `spawn_realtime` for `spawn_dedicated_thread`.
- `src/android/queue.rs` is new: the queue of tasks. GPUI has one and leaves it
  out on Android before that later version.
- `src/android/events.rs`: a touch has no time of its own in 0.3.0.
- `src/android/fonts.rs`: without the three functions 0.3.0 does not ask for.
- `src/android/window.rs`: drawing says nothing of its outcome, the sprite
  atlas is an `Arc`, and `on_hit_test_window_control` exists.
- `src/android/platform.rs`: lists glide as Android's own do, and not as an
  iPhone's, GPUI's default.
- `src/android/text_input.rs`: a keyboard is asked not to learn from a field
  without suggestions.
- `java/dev/zed/gpui/MirrorText.java` is new, taken out of `GpuiActivity`: a
  field that hides its text no longer restarts the keyboard at every key.
- `java/dev/zed/gpui/GpuiActivity.java`: the view that stands for the text
  field can only have the focus while there is a field. The keyboard came up by
  itself otherwise when the app was opened again.
- `src/android/back.rs` is new: 0.3.0 never says what Back does, so the app
  does, through `on_back`.
- `src/android/display.rs`, `src/android/window.rs`: the app can have all of it
  drawn larger or smaller than the phone's own scale, through `set_scale`.

The example, its scripts and the tests' runner were left out. Should GPUI take
in an Android backend, this folder is to go.

# sympHH for phones

[sympHH](https://github.com/symphh-rs/symphh-player) is a music player for
local folders, Navidrome and other Subsonic servers, and Jellyfin. This
repository is where it is being made for phones, iPhone and Android.

**It is not the app yet.** What is here is a bare test app: one screen that
plays a tone through [sympHH's engine](https://github.com/symphh-rs/symphh-engine).
It exists to find out what works on a phone before the real screens are built
on it:

- whether GPUI, the toolkit the desktop app is drawn with, draws and takes
  touches on the phone, in the app's own fonts and in Japanese;
- whether the engine's sound comes out of the phone;
- whether it keeps playing with the screen locked;
- whether a list scrolls under a finger the way a list should;
- whether GPUI Kit's parts, which the desktop app's screens are made of, work
  on a phone: a text field with the phone's keyboard, a slider, a switch and
  a button.

All five have been seen to work on an iPhone 11. The current build is about
keeping the text field clear of the keyboard.

It is written in Rust with [GPUI](https://github.com/zed-industries/gpui),
using GPUI's own iOS backend, which its authors call experimental. There is
no Android build yet: GPUI has no Android backend of its own so far.

Like sympHH itself, nearly all of this code was written by AI (Claude) under
its owner's direction. Every commit says so in a co-author line.

## Trying it on an iPhone

Every push is built on GitHub: open the newest run under
[Actions](https://github.com/symphh-rs/symphh-mobile/actions), and take
`sympHH-unsigned-ipa` from its artifacts. The IPA is not signed. Install it
with a tool that signs with your own Apple ID as it installs (iloader,
AltStore, SideStore). With a free Apple ID the app has to be signed again
every seven days.

Then press **Play the tone**, lock the screen, and see whether it plays on.

The app writes what happens into `symphh.log`, which shows in the Files app
under *On My iPhone → sympHH*, and which a computer the phone is plugged into
can copy. If something goes wrong, that file says what.

A second workflow, "iPhone simulator", started by hand, starts the app in an
iPhone simulator on GitHub and keeps pictures of it with its log. It is for
finding out that a build goes down at launch without installing it.

## Running it on a computer

The same app opens as a window the size of a phone, which is how its screens
are built and looked at:

```bash
cargo run
```

It needs what the desktop app needs to build (on Linux: the development
packages for Wayland or X11, Vulkan, fontconfig, ALSA and D-Bus). Its files
go under `~/.cache/symphh-mobile-dev`, away from the desktop app's.

## Building for an iPhone yourself

On a Mac with Xcode:

```bash
rustup target add aarch64-apple-ios
```

```bash
ios/bundle.sh aarch64-apple-ios
```

That leaves `dist/sympHH.app` and `dist/sympHH-unsigned.ipa`. There is no
Xcode project: the app is the Rust program, `ios/Info.plist` and two icon
pictures in a folder.

## Licence

GNU General Public License, version 3. See [LICENSE](LICENSE).

The Rubik and Gabarito fonts in `assets/fonts` are under the SIL Open Font
License; their licence texts are beside them.

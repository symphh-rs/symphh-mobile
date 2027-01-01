# sympHH for phones

[sympHH](https://github.com/symphh-rs/sympHH-desktop) is a music player for
local folders, Navidrome and other Subsonic servers, and Jellyfin. This is
its version for phones: the same engine, with screens made for a finger.

**It is new.** The Android app is tried in an emulator and on one phone with
Android 16. The iPhone app is built from the same code and has not been used on an
iPhone yet: only a small test app before it has, on one iPhone 11.

What is in it:

- one library across all your sources: Navidrome and other Subsonic servers, with
  all of their libraries or only some, Jellyfin, and music you copy onto the phone;
- songs, albums and artists in the order you like, playlists you can fill,
  rename and delete, and a search over everything;
- lyrics that follow the song, with furigana and a reading in Latin letters
  over and under Japanese, and a translation; for each song its own or the ones
  found online;
- a queue you can rearrange, clear and save as a playlist, and a shuffle that can
  play every song once; colours taken from the cover;
- listening along with somebody else on the same Navidrome server (0.62 or
  later): their song, at the same place in it;
- a visualiser over the whole screen, with the desktop app's twelve styles, two
  of the phone's own, and lyrics above or below;
- playing with the screen off, and the lock screen's controls;
- songs from servers kept on the phone after playing, up to a size you set,
  so that they play again without the network;
- an equaliser with ten bands, or with as many as you like anywhere, moved
  with a finger on their curve; it takes the profiles
  [AutoEq](https://autoeq.app) has for thousands of headphones, by name or from
  a file;
- crossfade, volume levelling, bass and treble, stereo width, crossfeed for
  headphones, speed with or without a change of pitch, another key at the same
  speed, and a page that shows what happens to the sound on its way to your
  ears;
- settings, with a search, for what swipes and double taps do, how lists and
  lyrics look, which tabs there are and what Home shows, saved to a file if you
  like;
- a sleep timer that can fade the music out, an equaliser for each pair of
  headphones, and another quality on mobile data.

It is written in Rust with [GPUI](https://github.com/zed-industries/gpui), on
[sympHH's engine](https://github.com/symphh-rs/symphh-engine). On an iPhone it
uses GPUI's own iOS backend, which its authors call experimental. For Android
GPUI has none, so the app carries one that has been proposed to it and not
reviewed yet; [android/backend](android/backend/README.md) says whose it is and
what was changed. A little Java around it holds the window, the notification
and the lock screen's controls.

Like sympHH itself, nearly all of this code was written by AI (Claude) under
its owner's direction. Every commit says so in a co-author line.

## Installing it on Android

It needs Android 8.0 or later on a 64-bit phone. Download the file that ends
in `android-arm64.apk` from the newest
[release](https://github.com/symphh-rs/symphh-mobile/releases) and open it on
the phone. Android asks whether the app you open it with may install others.
The app does not look for new versions itself.

Every push to `main` is built too: the newest "Android build" under
[Actions](https://github.com/symphh-rs/symphh-mobile/actions) has it as
`sympHH-arm64-v8a-apk` (downloading takes a GitHub account).

A newer version installs over an older one and keeps what is in the app. Builds
from before 31 December 2026 were each signed with a key of their own: such a
one has to be uninstalled once, and with it go your sources, likes, playlists
and queue.

**Your own music:** "Phone music" asks whether sympHH may read the music on the
phone, and plays what is in its Music folder. Android shows an app music files
only, so an `.lrc` file beside a song is not found; lyrics inside the song are.

**Leaving it:** the music plays on when you go home or switch the screen off.
Wiping the app away from the recent ones ends it.

If something goes wrong, `Android/data/io.github.symphhrs.symphh/files/symphh.log`
says what. A computer the phone is plugged into can read it.

## Installing it on an iPhone

Download the file that ends in `iphone-unsigned.ipa` from the newest
[release](https://github.com/symphh-rs/symphh-mobile/releases) that has one.
The IPA is not signed. Install it
with a tool that signs with your own Apple ID as it installs (iloader,
AltStore, SideStore). With a free Apple ID the app has to be signed again
every seven days. Installing a newer build over an older one keeps your
sources, likes, playlists and queue.

**Your own music:** copy it into the sympHH folder in the Files app, under
*On My iPhone*. An `.lrc` file beside a song is used for its lyrics.

**A server at home:** iOS asks once whether sympHH may reach your local
network. Without that it cannot see the server.

If something goes wrong, `symphh.log` in the same folder says what.

A second workflow, "iPhone simulator", started by hand, starts the app in an
iPhone simulator on GitHub and keeps pictures of it with its log. It is for
finding out that a build goes down at launch without installing it.

## What it sends out

What you play is told to your own servers. For lyrics
that neither the song nor your server has it asks LRCLIB, with the iTunes
Store's help in finding the song, and for a missing album cover the iTunes
Store, MusicBrainz and the Cover Art Archive; they get the artist's and the
song's or album's name. Both can be switched off in Settings. Even then LRCLIB
is asked about a song that you choose the online lyrics for. A translation is
looked for at LRCLIB and made by MyMemory, and only when you ask for one, also
with the rest switched off. A Japanese dictionary comes from GitHub, once you
have picked one.
Your password is used once to sign in and is not kept.

## Running it on a computer

The same app opens as a window the size of a phone, which is how its screens
are built and looked at:

```bash
cargo run
```

It needs what the desktop app needs to build (on Linux: the development
packages for Wayland or X11, Vulkan, fontconfig, ALSA and D-Bus). Its files
go under `~/.cache/symphh-mobile-dev`, away from the desktop app's.

## Building for Android yourself

With Android's SDK (platform 36 or later, and build-tools), an NDK and a
JDK, and `ANDROID_HOME` and `ANDROID_NDK_HOME` naming the first two:

```bash
rustup target add aarch64-linux-android
```

```bash
cargo install cargo-ndk --locked
```

```bash
android/apk.sh
```

That leaves `dist/sympHH-arm64-v8a.apk`. There is no Gradle project: the app is
the Rust library, a few Java classes, the icons and the manifest. The head of
the script says how to sign with a key of your own, so that an update keeps
what is in the app.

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

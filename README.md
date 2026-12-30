# sympHH for phones

[sympHH](https://github.com/symphh-rs/symphh-player) is a music player for
local folders, Navidrome and other Subsonic servers, and Jellyfin. This is
its version for phones: the same engine, with screens made for a finger.

**It is new, and for iPhone only so far.** It has been tried on one iPhone 11.
There is no Android build: GPUI, the toolkit it is drawn with, has no Android
backend of its own yet.

What is in it:

- one library across all your sources: Navidrome and other Subsonic servers,
  Jellyfin, and music you copy onto the phone;
- songs, albums, artists, playlists and a search over everything;
- lyrics that follow the song, with furigana and a reading in Latin letters
  over and under Japanese, and a translation;
- a queue you can rearrange, a visualiser, colours taken from the cover;
- playing with the screen locked, and the lock screen's controls;
- songs from servers kept on the phone after playing, up to a size you set,
  so that they play again without the network.

What the desktop app has and this has not yet: the equaliser and the other
sound settings, eleven of the twelve visualisers, renaming and deleting
playlists, artist biographies.

It is written in Rust with [GPUI](https://github.com/zed-industries/gpui),
using GPUI's own iOS backend, which its authors call experimental, on
[sympHH's engine](https://github.com/symphh-rs/symphh-engine).

Like sympHH itself, nearly all of this code was written by AI (Claude) under
its owner's direction. Every commit says so in a co-author line.

## Installing it on an iPhone

Every push is built on GitHub: open the newest run under
[Actions](https://github.com/symphh-rs/symphh-mobile/actions), and take
`sympHH-unsigned-ipa` from its artifacts. The IPA is not signed. Install it
with a tool that signs with your own Apple ID as it installs (iloader,
AltStore, SideStore). With a free Apple ID the app has to be signed again
every seven days. Installing a newer build over an older one keeps your
sources, likes, playlists and queue.

**Your own music:** copy it into the sympHH folder in the Files app, under
*On My iPhone*. An `.lrc` file beside a song is used for its lyrics.

**A server at home:** iOS asks once whether sympHH may reach your local
network. Without that it cannot see the server.

**What it sends out:** what you play is told to your own servers. For lyrics
that neither the song nor your server has it asks LRCLIB, and for a missing
album cover the iTunes Store, MusicBrainz and the Cover Art Archive; they get
the artist's and the song's or album's name. Both can be switched off in
Settings. A translation is made by MyMemory, and only when you ask for one.
Your password is used once to sign in and is not kept.

If something goes wrong, `symphh.log` in the same folder says what.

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

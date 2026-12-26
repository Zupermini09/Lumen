<p align="center"><img src="assets/icon/lumen-256.png" width="112" alt=""></p>
<h1 align="center">Lumen</h1>
<p align="center">A native Jellyfin app for Mac, Windows, Linux, Android, iPhone, iPad and your TV.</p>

Lumen is written in Rust and draws everything itself: no browser inside, so menus open the moment you click them, also
in the middle of a 4K film.

- **Plays with VLC.** If VLC does not start or shows no picture, Lumen switches to **mpv** by itself. If that fails too,
  your server converts the video. Only when nothing is left do you get a message, and it says what is wrong and how to
  fix it.
- **Original quality** by default, with HDR10, HLG and Dolby Vision (with an HDR10 base) adapted to your screen.
- **Made for the couch and the desk:** resume, next episode, skip intro and credits, chapters, previews on the time
  line, subtitles in your language, your own list, libraries as posters or as a list.
- **Dark** on every page, in windows from 480 × 400 up.
- **Sign in** with a password or with Quick Connect.

## Install

Take the file for your system from the [releases](https://github.com/Zupermini09/Lumen/releases). Between releases,
every [build](https://github.com/Zupermini09/Lumen/actions/workflows/build.yml) has them under *Artifacts*.

### Mac (Apple Silicon)

Open the `.dmg` and drag Lumen to Applications. VLC and mpv are inside. Lumen has no paid Apple signature, so the first
time macOS stops it: open **System Settings → Privacy & Security**, scroll down and press **Open Anyway**. Or run this
once:

```bash
xattr -dr com.apple.quarantine /Applications/Lumen.app
```

### Windows

Run the `setup.exe`, or unpack the portable zip anywhere. VLC and mpv are inside. If SmartScreen appears, press
**More info → Run anyway**.

### Linux

VLC comes along as a dependency, mpv as a recommendation.

Debian 12 or newer, Ubuntu 22.04 or newer:

```bash
sudo apt install ./lumen_*_amd64.deb
```

Fedora:

```bash
sudo dnf install ./lumen-*.x86_64.rpm
```

Arch:

```bash
sudo pacman -U lumen-*-x86_64.pkg.tar.zst
```

```bash
sudo pacman -S --needed mpv
```

To remove Lumen again, use `sudo apt remove lumen`, `sudo dnf remove lumen` or `sudo pacman -Rns lumen`. Your settings
and sign-in stay in `~/.config/Lumen`, pictures in `~/.cache/Lumen` and the log in `~/.local/share/Lumen`; delete those
folders to remove everything.

Fedora leaves some codecs out of its own packages. If a film ends up being converted by your server, get the full
`vlc-plugins-freeworld` and `ffmpeg` from [RPM Fusion](https://rpmfusion.org/Configuration).

### Android phones, tablets and TVs

One app for all of them, for Android 8 and newer. Take the `.apk` and open it on the phone; Android asks once whether
your browser may install apps. On a TV, the easiest way is an app like *Downloader*, or from a computer:

```bash
adb install lumen-*-android.apk
```

The files under *Artifacts* that end in `-test.apk` are signed with a throwaway key: fine for trying out, but the next
version does not install over them.

On Android, Lumen plays with the player that is built into the system, and your server converts what the device cannot
decode.

## Keys in the player

| Key | |
|---|---|
| Space, K | Pause |
| ← → | Skip back, forward |
| J, L | 30 seconds back, forward |
| PgUp, PgDn | Chapter before, after |
| N | Next episode |
| Enter | Skip intro, play next |
| ↑ ↓, wheel | Volume |
| M | Sound off, on |
| [ ] | Slower, faster |
| F, double click | Full screen |
| S, C | Next subtitles |
| G, H | Subtitles earlier, later |
| Shift G, H | Sound earlier, later |
| T, A | Sound and subtitles |
| Q | Quality and speed |
| X | Chapters |
| E | Episodes |
| ?, F1 | These keys |
| Esc | Close menu, then video |
| Backspace | Close the video |

The same list is in *Settings* and behind `?` while a video plays. Ctrl+F (⌘F) searches from anywhere.

## When something does not work

The message on screen has the details under it, with a button to copy them. The log is under *Settings → Open the log*;
it never contains your password or access token.

To check a player without a server:

```bash
lumen --probe film.mkv --engine vlc
```

To see how Lumen behaves without a player, set `LUMEN_BREAK=vlc` or `LUMEN_BREAK=vlc,mpv`.

## No Live TV yet

Lumen does not have Live TV. We could not get it working, and we have no working Live TV to test it with. If you know
how to add it, feel free to contribute: open a pull request. An earlier attempt, with a guide, channels and recordings,
is in commit [`78975ea`](https://github.com/Zupermini09/Lumen/commit/78975ea159d1227cb26735289c882fb0b48275d5) if you
want a starting point.

## Build

You need [Rust](https://rustup.rs). VLC 3 or mpv is found when Lumen starts, not when it is built.

```bash
cargo run --release
```

`packaging/linux/build.sh`, `packaging/macos/build.sh` and `packaging/windows/build.ps1` make the finished packages in
`dist/`.

The part that talks to the server is a crate of its own, in `core/`, so that apps for other systems can share it.
`mobile/` is the bridge from there to Kotlin and Swift, and `android/` is the Android app. For that one you also need
the Android SDK with NDK 28, Java 17 or newer, and `cargo install cargo-ndk`:

```bash
android/build.sh
```

### iPhone, iPad and Apple TV

`apple/` is the app for iPhone and iPad (iOS 17 or newer) and Apple TV (tvOS 18 or newer), written in SwiftUI. Both play
the original file: the iPhone with mpv, the Apple TV with Apple's own player and FFmpeg in front of it. It is not in the
releases, so you build it and put it on your device yourself. You need a Mac with Xcode 26 or newer and its iOS or tvOS
platform, and `brew install xcodegen`. This makes the project:

```bash
apple/build.sh
```

1. Open `apple/Lumen.xcodeproj` and add your Apple account under *Xcode → Settings*. A free one is enough.
2. Connect the device. An iPhone or iPad goes in with a cable. For an Apple TV, open *Settings → Remotes and Devices →
   Remote App and Devices* on the TV, then pair it on the Mac with the code it shows. In Xcode 27 you pair in Device Hub,
   which *Manage Devices…* opens; before that it was *Window → Devices and Simulators*.
3. Choose the target, `Lumen` for iPhone and iPad or `LumenTV` for Apple TV, and pick your team under *Signing &
   Capabilities*. If Xcode says the bundle identifier is taken, change it to one of your own.
4. Choose the same scheme and your device at the top, and press Run.

With a free Apple account the app opens for seven days, then press Run again. `apple/build.sh` makes the project anew, so
pick your team again after it.

On Linux, [xtool](https://xtool.sh) can build it for iPhone and iPad, but not for Apple TV. Install Swift, xtool and zip, run
`xtool setup` once, and then:

```bash
apple/build-linux.sh install
```

This puts Lumen on the iPhone that is plugged in. The seven days count here too.

## Licence

[GPL-3.0](LICENSE). VLC and mpv belong to their makers. Lumen is not part of the Jellyfin project.

The apps for Apple devices stand on the work of others:

- The player for iPhone and iPad comes from [Streamyfin](https://github.com/streamyfin/streamyfin) (MPL-2.0), see
  [`apple/Streamyfin`](apple/Streamyfin/README.md), with its [build of mpv](https://github.com/streamyfin/MPVKit)
  (LGPL-3.0).
- The player for Apple TV is [AetherEngine](https://github.com/superuser404notfound/AetherEngine) (LGPL-3.0), the one that
  [Swiftly](https://github.com/paulherter/swiftly-player) uses too.

<p align="center"><img src="assets/icon/lumen-256.png" width="112" alt=""></p>
<h1 align="center">Lumen</h1>
<p align="center">A native Jellyfin app for Mac, Windows and Linux.</p>

Lumen is written in Rust and draws everything itself: no browser inside, so menus open the moment you click them, also
in the middle of a 4K film.

- **Plays with VLC.** If VLC does not start or shows no picture, Lumen switches to **mpv** by itself. If that fails too,
  the server converts the video. Only when nothing is left do you get a message, and it says what is wrong and how to
  fix it.
- **Original quality** by default, with HDR10, HLG and Dolby Vision (with an HDR10 base) adapted to your screen.
- **Resume, next episode, skip intro and credits,** chapters, previews on the time line, choice of sound and subtitles
  before you press Play, and My List.
- **Dark** on every page, in any window from 340 × 240 up.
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

Fedora leaves some codecs out of its own packages. If a film ends up being converted by the server, get the full
`vlc-plugins-freeworld` and `ffmpeg` from [RPM Fusion](https://rpmfusion.org/Configuration).

## Keys in the player

| Key | |
|---|---|
| Space, K | Pause |
| ← → | Skip back, forward |
| J, L | 30 seconds back, forward |
| PgUp PgDn | Chapter before, after |
| N | Next episode |
| Enter | Skip intro, play next |
| ↑ ↓, wheel | Volume |
| M | Sound off, on |
| S, C | Next subtitles |
| G, H | Subtitles earlier, later |
| Shift G, H | Sound earlier, later |
| [ ] | Slower, faster |
| F, double click | Full screen |
| T | List of subtitles |
| A | List of sound tracks |
| E | Episodes |
| X | Chapters |
| Q | Quality |
| R | Speed |
| I | About this file |
| O | Keep the controls up |
| ?, F1 | These keys |
| Esc | Close menu, then video |
| Backspace | Close the video |

The arrows skip 5 to 30 seconds, as chosen in Settings. Ctrl+F (⌘F) searches from anywhere.

## When something does not work

The message on screen has the details under it, with a button to copy them. The log is under *Settings → Open the log*;
it never contains your password or access token.

To check a player without a server:

```bash
lumen --probe film.mkv --engine vlc
```

To see how Lumen behaves without a player, set `LUMEN_BREAK=vlc` or `LUMEN_BREAK=vlc,mpv`.

## Build

You need [Rust](https://rustup.rs). VLC 3 or mpv is found when Lumen starts, not when it is built.

```bash
cargo run --release
```

`packaging/linux/build.sh`, `packaging/macos/build.sh` and `packaging/windows/build.ps1` make the finished packages in
`dist/`.

## Licence

[GPL-3.0](LICENSE). VLC and mpv belong to their makers. Lumen is not part of the Jellyfin project.

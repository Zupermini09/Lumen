# The player for iPhone and iPad

These files come from [Streamyfin](https://github.com/streamyfin/streamyfin), folder `modules/mpv-player/ios`, at commit
`14650f57bcf6cc746238d986f998f90b6081849e`. They are under the [Mozilla Public License 2.0](LICENSE.txt), also with the
changes made here. The rest of Lumen is under GPL-3.0.

Changed for Lumen:

- `PlayerLog.swift` is new and takes the place of Streamyfin's `Logger`; the other files call it by that name.
- `PlayerEngineProtocols.swift` leaves out the parts for casting to a TV.

They play through [MPVKit](https://github.com/streamyfin/MPVKit), Streamyfin's build of mpv and FFmpeg (LGPL-3.0), which
is fetched when the app is built. The Noto fonts in `Fonts/` are for subtitles and are under the
[SIL Open Font License](Fonts/OFL.txt).

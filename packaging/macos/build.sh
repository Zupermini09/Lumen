#!/usr/bin/env bash
# Builds Lumen.app (Apple Silicon) with VLC inside, and a .dmg, into dist/.
# With homebrew's mpv installed, mpv goes in too, as the backup player.
set -euo pipefail
cd "$(dirname "$0")/../.."

VLC=3.0.24
VLC_SHA256=64a89d93cdd30b0e97131743e246373db82d6826ea882d265d46d74b136da2b7
VERSION=${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
export MACOSX_DEPLOYMENT_TARGET=12.0

[[ $(uname -m) == arm64 ]] || { echo "This has to run on a Mac with Apple Silicon."; exit 1; }
cargo build --release --locked

app=dist/Lumen.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Frameworks/vlc" vendor
cp target/release/lumen "$app/Contents/MacOS/"
cp assets/icon/lumen.icns LICENSE "$app/Contents/Resources/"
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

# VLC, from the people who make it.
dmg=vendor/vlc-$VLC-arm64.dmg
[[ -f $dmg ]] || curl -fL --retry 3 -o "$dmg" "https://get.videolan.org/vlc/$VLC/macosx/vlc-$VLC-arm64.dmg"
echo "$VLC_SHA256  $dmg" | shasum -a 256 -c -
mount=$(mktemp -d)
hdiutil attach "$dmg" -nobrowse -readonly -quiet -mountpoint "$mount"
cp -R "$mount/VLC.app/Contents/MacOS/lib" "$mount/VLC.app/Contents/MacOS/plugins" "$app/Contents/Frameworks/vlc/"
hdiutil detach "$mount" -quiet
# Lumen draws its own window, so VLC's windows are only weight.
rm -f "$app"/Contents/Frameworks/vlc/plugins/lib{macosx,qt,skins2,ncurses,lua}_plugin.dylib

# mpv and everything it needs.
if command -v brew >/dev/null && [[ -f $(brew --prefix)/lib/libmpv.2.dylib ]]; then
  command -v dylibbundler >/dev/null || brew install dylibbundler
  mkdir -p "$app/Contents/Frameworks/mpv"
  cp -L "$(brew --prefix)/lib/libmpv.2.dylib" "$app/Contents/Frameworks/mpv/"
  chmod u+w "$app/Contents/Frameworks/mpv/libmpv.2.dylib"
  dylibbundler -b -of -cd -x "$app/Contents/Frameworks/mpv/libmpv.2.dylib" -d "$app/Contents/Frameworks/mpv/" -p @loader_path/ -s "$(brew --prefix)/lib" >/dev/null
  # Each run path once: macOS refuses libraries that list one twice.
  for lib in "$app"/Contents/Frameworks/mpv/*.dylib; do
    otool -l "$lib" | awk '/LC_RPATH/{r=1} r&&/path /{print $2; r=0}' | sort | uniq -d | while read -r path; do
      install_name_tool -delete_rpath "$path" "$lib"
    done
  done
fi

# Not a paid Apple signature, but Apple Silicon runs nothing without at least this one.
find "$app/Contents/Frameworks" -name '*.dylib' -print0 | xargs -0 codesign --force --sign - --timestamp=none
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app"

staging=$(mktemp -d)
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
rm -f "dist/Lumen-$VERSION-macos-arm64.dmg"
hdiutil create -volname Lumen -srcfolder "$staging" -format UDZO -ov -quiet "dist/Lumen-$VERSION-macos-arm64.dmg"
rm -rf "$staging"
ls -lh dist

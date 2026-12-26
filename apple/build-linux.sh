#!/bin/bash
# Builds Lumen for iPhone and iPad on Linux, with xtool (https://xtool.sh).
#   ./build-linux.sh            makes xtool/Lumen.app
#   ./build-linux.sh install    also signs it and puts it on the iPhone that is plugged in
# Needs Swift, zip, xtool after `xtool setup`, and Rust from rustup. xtool cannot build for Apple TV.
set -euo pipefail
cd "$(dirname "$0")/.."

target=aarch64-apple-ios
if [ -n "${XDG_CONFIG_HOME:-}" ]; then swiftpm=$XDG_CONFIG_HOME/swiftpm; else swiftpm=$HOME/.swiftpm; fi
sdk=${XTOOL_SDK:-$swiftpm/swift-sdks/darwin.artifactbundle}/Developer/Platforms/iPhoneOS.platform/Developer/SDKs/iPhoneOS.sdk
if [ ! -d "$sdk" ]; then echo "The iPhone SDK is not there yet ($sdk). Run 'xtool setup' first." >&2; exit 1; fi
toolchain=$(dirname "$(readlink -f "$(command -v swiftc)")")

rustup target add "$target"
SDKROOT=$sdk IPHONEOS_DEPLOYMENT_TARGET=17.0 CC_aarch64_apple_ios=$toolchain/clang AR_aarch64_apple_ios=$toolchain/llvm-ar \
  cargo rustc -p lumen-mobile --lib --release --target "$target" --crate-type staticlib
cargo build -p lumen-mobile
out=$(cargo metadata --format-version 1 --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')

rm -rf apple/Generated apple/build
framework=apple/build/LumenCoreFFI.xcframework
mkdir -p apple/Generated "$framework/ios-arm64/Headers/LumenCoreFFI"
cargo run -q -p lumen-mobile --features bindgen --bin uniffi-bindgen -- generate "$out/debug/liblumen_mobile.so" --language swift --no-format --out-dir apple/build/bridge
mv apple/build/bridge/LumenCore.swift apple/Generated/
mv apple/build/bridge/LumenCoreFFI.h "$framework/ios-arm64/Headers/LumenCoreFFI/"
mv apple/build/bridge/LumenCoreFFI.modulemap "$framework/ios-arm64/Headers/LumenCoreFFI/module.modulemap"
cp "$out/$target/release/liblumen_mobile.a" "$framework/ios-arm64/"
# What `xcodebuild -create-xcframework` writes on a Mac.
cat > "$framework/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AvailableLibraries</key>
	<array>
		<dict>
			<key>BinaryPath</key>
			<string>liblumen_mobile.a</string>
			<key>HeadersPath</key>
			<string>Headers</string>
			<key>LibraryIdentifier</key>
			<string>ios-arm64</string>
			<key>LibraryPath</key>
			<string>liblumen_mobile.a</string>
			<key>SupportedArchitectures</key>
			<array>
				<string>arm64</string>
			</array>
			<key>SupportedPlatform</key>
			<string>ios</string>
		</dict>
	</array>
	<key>CFBundlePackageType</key>
	<string>XFWK</string>
	<key>XCFrameworkFormatVersion</key>
	<string>1.0</string>
</dict>
</plist>
PLIST
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sed "s/@VERSION@/$version/" apple/Info-xtool.plist > apple/build/Info-xtool.plist

cd apple
LUMEN_IOS_SDK=$(sed -n 's/.*"Version" *: *"\([0-9.]*\)".*/\1/p' "$sdk/SDKSettings.json" | head -1)
[ -n "$LUMEN_IOS_SDK" ] || LUMEN_IOS_SDK=$(readlink -f "$sdk" | sed 's/.*iPhoneOS\([0-9.]*\)\.sdk/\1/')
export LUMEN_IOS_SDK
if [ "${1:-}" = install ]; then xtool dev run --configuration release; else xtool dev build --configuration release; fi

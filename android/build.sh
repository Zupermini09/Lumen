#!/bin/bash
# Builds the Rust part for Android, writes the Kotlin side of the bridge, and builds the app.
#   ./build.sh            the app for phones, tablets and TVs
#   ./build.sh rust       only the Rust part, before working in Android Studio
# Needs: Rust, cargo-ndk, the Android SDK (ANDROID_HOME) with an NDK, and Java 17 or newer.
set -euo pipefail
cd "$(dirname "$0")"

targets=(aarch64-linux-android armv7-linux-androideabi x86_64-linux-android)
if command -v rustup > /dev/null; then rustup target add "${targets[@]}" 2> /dev/null; fi

cd ..
# 16 KB pages come with the NDK since version 28: newer phones refuse anything else.
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 --platform 26 -o android/app/src/main/jniLibs build --release -p lumen-mobile &
rust=$!
cargo build -p lumen-mobile
out=$(cargo metadata --format-version 1 --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')
library=$out/debug/liblumen_mobile.so
[ -f "$library" ] || library=$out/debug/liblumen_mobile.dylib
rm -rf android/app/src/generated
cargo run -q -p lumen-mobile --features bindgen --bin uniffi-bindgen -- generate "$library" --language kotlin --no-format --out-dir android/app/src/generated/kotlin
wait $rust
cd android
if [ "${1:-}" != rust ]; then
    ./gradlew "${@:-assembleRelease}"
    ls -l app/build/outputs/apk/release/*.apk
fi

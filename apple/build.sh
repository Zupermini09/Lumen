#!/bin/bash
# Builds the Rust part for iPhone, iPad and Apple TV, writes the Swift side of the bridge, and makes the Xcode project.
#   ./build.sh            everything, then open Lumen.xcodeproj
#   ./build.sh sim        only for the simulators and not optimised, which is quicker
# Needs a Mac with Xcode, Rust from rustup, and `brew install xcodegen`.
set -euo pipefail
cd "$(dirname "$0")/.."

export IPHONEOS_DEPLOYMENT_TARGET=17.0 TVOS_DEPLOYMENT_TARGET=17.0
targets=(aarch64-apple-ios-sim aarch64-apple-tvos-sim) profile=dev folder=debug
if [ "${1:-}" != sim ]; then targets+=(aarch64-apple-ios aarch64-apple-tvos) profile=release folder=release; fi
rustup target add "${targets[@]}"

for target in "${targets[@]}"; do cargo rustc -p lumen-mobile --lib --profile "$profile" --target "$target" --crate-type staticlib; done
cargo build -p lumen-mobile
out=$(cargo metadata --format-version 1 --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')

rm -rf apple/Generated apple/build
# In a folder of its own, or it would lie on top of the module map of another library.
headers=apple/build/headers/LumenCoreFFI
mkdir -p apple/Generated "$headers"
cargo run -q -p lumen-mobile --features bindgen --bin uniffi-bindgen -- generate "$out/debug/liblumen_mobile.dylib" --language swift --no-format --out-dir apple/build/bridge
mv apple/build/bridge/LumenCore.swift apple/Generated/
mv apple/build/bridge/LumenCoreFFI.h "$headers/"
mv apple/build/bridge/LumenCoreFFI.modulemap "$headers/module.modulemap"

libraries=()
for target in "${targets[@]}"; do libraries+=(-library "$out/$target/$folder/liblumen_mobile.a" -headers apple/build/headers); done
xcodebuild -create-xcframework "${libraries[@]}" -output apple/build/LumenCoreFFI.xcframework

cd apple
xcodegen generate

// swift-tools-version: 5.9
import PackageDescription

// Streamyfin's build of mpv and FFmpeg for iPhone, LGPL 3 or later: https://github.com/streamyfin/MPVKit
// It comes as one static framework without a package of its own.
let package = Package(
    name: "MPVKit",
    platforms: [.iOS(.v15)],
    products: [.library(name: "MPV", targets: ["MPV", "MPVKit"])],
    targets: [
        .target(
            name: "MPV", dependencies: ["MPVKit"],
            linkerSettings: ["AVFoundation", "AudioToolbox", "CoreAudio", "CoreVideo", "CoreMedia", "Metal", "QuartzCore", "VideoToolbox"].map { .linkedFramework($0) }
                + ["bz2", "iconv", "expat", "resolv", "xml2", "z", "c++"].map { .linkedLibrary($0) }),
        .binaryTarget(
            name: "MPVKit", url: "https://github.com/streamyfin/MPVKit/releases/download/1.1.1-av1/MPVKit.xcframework.zip",
            checksum: "6a377a3dfa45986febf3e1b3032bf735158a036938a9952c1d88a7eb9aecda1d"),
    ]
)

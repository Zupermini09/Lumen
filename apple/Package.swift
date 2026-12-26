// swift-tools-version: 6.0
// For building the iPhone and iPad app without a Mac, with xtool. See build-linux.sh. Xcode uses project.yml instead.
import PackageDescription

// Without this the app is marked as made for iOS 17, and iOS then gives it the look of that time.
let sdk = Context.environment["LUMEN_IOS_SDK"] ?? "27.0"
let madeFor = ["-platform_version", "ios", "17.0", sdk].flatMap { ["-Xlinker", $0] }

let package = Package(
    name: "Lumen",
    platforms: [.iOS(.v17)],
    products: [.library(name: "Lumen", targets: ["Lumen"])],
    dependencies: [.package(path: "MPVKit")],
    targets: [
        .target(
            name: "Lumen",
            dependencies: ["LumenCoreFFI", .product(name: "MPV", package: "MPVKit")],
            path: ".",
            // The player for Apple TV stays out, xtool only builds for iPhone and iPad.
            exclude: ["Resources", "build", "build.sh", "build-linux.sh", "project.yml", "xtool.yml", "Info-xtool.plist", "MPVKit", "TV",
                      "Streamyfin/Fonts", "Streamyfin/LICENSE.txt", "Streamyfin/README.md"],
            sources: ["Sources", "Generated", "Phone", "Streamyfin"],
            linkerSettings: [.linkedFramework("Security"), .linkedFramework("SystemConfiguration"), .unsafeFlags(madeFor)]
        ),
        .binaryTarget(name: "LumenCoreFFI", path: "build/LumenCoreFFI.xcframework"),
    ],
    swiftLanguageModes: [.v5]
)

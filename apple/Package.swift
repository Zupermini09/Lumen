// swift-tools-version: 6.0
// For building the iPhone and iPad app without a Mac, with xtool. See build-linux.sh. Xcode uses project.yml instead.
import PackageDescription

let package = Package(
    name: "Lumen",
    platforms: [.iOS(.v17)],
    products: [.library(name: "Lumen", targets: ["Lumen"])],
    targets: [
        .target(
            name: "Lumen",
            dependencies: ["LumenCoreFFI"],
            path: ".",
            exclude: ["Resources", "build", "build.sh", "build-linux.sh", "project.yml", "xtool.yml", "Info-xtool.plist"],
            sources: ["Sources", "Generated"],
            linkerSettings: [.linkedFramework("Security"), .linkedFramework("SystemConfiguration")]
        ),
        .binaryTarget(name: "LumenCoreFFI", path: "build/LumenCoreFFI.xcframework"),
    ],
    swiftLanguageModes: [.v5]
)

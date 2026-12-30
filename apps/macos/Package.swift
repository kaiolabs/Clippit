// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "ClippitMac",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "ClippitIPC", targets: ["ClippitIPC"]),
        .executable(name: "clippit-macos-probe", targets: ["ClippitProbe"]),
        .executable(name: "Clippit", targets: ["ClippitApp"]),
        .executable(name: "clippit-desktop-selftest", targets: ["ClippitDesktopChecks"]),
    ],
    targets: [
        .target(name: "ClippitIPC"),
        .executableTarget(name: "ClippitProbe", dependencies: ["ClippitIPC"]),
        .target(name: "ClippitDesktop", dependencies: ["ClippitIPC"]),
        .executableTarget(name: "ClippitApp", dependencies: ["ClippitDesktop", "ClippitIPC"]),
        .executableTarget(name: "ClippitDesktopChecks", dependencies: ["ClippitDesktop", "ClippitIPC"]),
        .testTarget(
            name: "ClippitIPCTests",
            dependencies: ["ClippitIPC"],
            resources: [.copy("Fixtures")]
        ),
    ]
)

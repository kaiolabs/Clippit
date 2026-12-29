// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "ClippitMac",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "ClippitIPC", targets: ["ClippitIPC"]),
        .executable(name: "clippit-macos-probe", targets: ["ClippitProbe"]),
    ],
    targets: [
        .target(name: "ClippitIPC"),
        .executableTarget(name: "ClippitProbe", dependencies: ["ClippitIPC"]),
        .testTarget(
            name: "ClippitIPCTests",
            dependencies: ["ClippitIPC"],
            resources: [.copy("Fixtures")]
        ),
    ]
)

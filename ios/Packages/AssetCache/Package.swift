// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "AssetCache",
    platforms: [.iOS(.v26)],
    products: [.library(name: "AssetCache", targets: ["AssetCache"])],
    dependencies: [.package(path: "../Core")],
    targets: [
        .target(name: "AssetCache", dependencies: ["Core"]),
        .testTarget(name: "AssetCacheTests", dependencies: ["AssetCache", "Core"]),
    ]
)

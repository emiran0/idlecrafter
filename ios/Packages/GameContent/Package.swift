// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "GameContent",
    platforms: [.iOS(.v26)],
    products: [.library(name: "GameContent", targets: ["GameContent"])],
    dependencies: [.package(path: "../Core")],
    targets: [
        .target(name: "GameContent", dependencies: ["Core"]),
        .testTarget(name: "GameContentTests", dependencies: ["GameContent", "Core"]),
    ]
)

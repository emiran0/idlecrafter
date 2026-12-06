// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Realtime",
    platforms: [.iOS(.v26)],
    products: [.library(name: "Realtime", targets: ["Realtime"])],
    dependencies: [.package(path: "../Core")],
    targets: [
        .target(name: "Realtime", dependencies: ["Core"]),
        .testTarget(name: "RealtimeTests", dependencies: ["Realtime", "Core"]),
    ]
)

// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "AuthFeature",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "AuthFeature", targets: ["AuthFeature"])],
    dependencies: [
        .package(path: "../../Core"),
        .package(path: "../../DesignSystem"),
    ],
    targets: [
        .target(name: "AuthFeature", dependencies: ["Core", "DesignSystem"], resources: [.process("Resources")]),
        .testTarget(name: "AuthFeatureTests", dependencies: ["AuthFeature", "Core"]),
    ]
)

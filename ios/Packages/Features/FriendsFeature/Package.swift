// swift-tools-version: 6.2
import PackageDescription

// Feature package (IOS §2): depends on shared packages only, never on another feature.
let package = Package(
    name: "FriendsFeature",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "FriendsFeature", targets: ["FriendsFeature"])],
    dependencies: [
        .package(path: "../../Core"),
        .package(path: "../../APIClient"),
        .package(path: "../../DesignSystem"),
        .package(path: "../../GameContent"),
        .package(path: "../../GameState"),
    ],
    targets: [
        .target(name: "FriendsFeature", dependencies: ["Core", "APIClient", "DesignSystem", "GameContent", "GameState"]),
        .testTarget(
            name: "FriendsFeatureTests",
            dependencies: ["FriendsFeature", "Core", "APIClient", "GameContent", "GameState"]
        ),
    ]
)

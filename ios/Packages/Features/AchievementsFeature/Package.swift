// swift-tools-version: 6.2
import PackageDescription

// Feature package (IOS §2): depends on shared packages only, never on another feature.
let package = Package(
    name: "AchievementsFeature",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "AchievementsFeature", targets: ["AchievementsFeature"])],
    dependencies: [
        .package(path: "../../Core"),
        .package(path: "../../APIClient"),
        .package(path: "../../DesignSystem"),
        .package(path: "../../GameContent"),
        .package(path: "../../GameState"),
    ],
    targets: [
        .target(name: "AchievementsFeature", dependencies: ["Core", "APIClient", "DesignSystem", "GameContent", "GameState"]),
        .testTarget(
            name: "AchievementsFeatureTests",
            dependencies: ["AchievementsFeature", "Core", "APIClient", "GameContent", "GameState"]
        ),
    ]
)

// swift-tools-version: 6.2
import PackageDescription

// Feature package (IOS §2): depends on shared packages only, never on another feature.
let package = Package(
    name: "SkillsFeature",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "SkillsFeature", targets: ["SkillsFeature"])],
    dependencies: [
        .package(path: "../../Core"),
        .package(path: "../../APIClient"),
        .package(path: "../../DesignSystem"),
        .package(path: "../../GameContent"),
        .package(path: "../../GameState"),
    ],
    targets: [
        .target(name: "SkillsFeature", dependencies: ["Core", "APIClient", "DesignSystem", "GameContent", "GameState"]),
        .testTarget(
            name: "SkillsFeatureTests",
            dependencies: ["SkillsFeature", "Core", "APIClient", "GameContent", "GameState"]
        ),
    ]
)

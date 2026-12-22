// swift-tools-version: 6.2
import PackageDescription

// The player's settled state from the server (`GET /v1/me/state` and every gameplay
// response), shared by every feature (IOS §5, D43).
let package = Package(
    name: "GameState",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "GameState", targets: ["GameState"])],
    dependencies: [
        .package(path: "../Core"),
        .package(path: "../APIClient"),
        .package(path: "../DesignSystem"),
        .package(path: "../GameContent"),
    ],
    targets: [
        .target(name: "GameState", dependencies: ["Core", "APIClient", "DesignSystem", "GameContent"]),
        .testTarget(name: "GameStateTests", dependencies: ["GameState", "Core", "APIClient", "GameContent"]),
    ]
)

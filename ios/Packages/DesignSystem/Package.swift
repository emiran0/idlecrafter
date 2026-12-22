// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "DesignSystem",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "DesignSystem", targets: ["DesignSystem"])],
    targets: [
        // Pixelify Sans and Alegreya Sans (SIL Open Font License 1.1, see Resources/Fonts).
        .target(name: "DesignSystem", resources: [.process("Resources")]),
        .testTarget(name: "DesignSystemTests", dependencies: ["DesignSystem"]),
    ]
)

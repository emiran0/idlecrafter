// swift-tools-version: 6.2
import PackageDescription

// The client is generated from openapi/openapi.json by Apple's swift-openapi-generator build
// plugin (IOS §4). Xcode asks once to "Trust & Enable" it; CI passes -skipPackagePluginValidation.
let package = Package(
    name: "APIClient",
    platforms: [.iOS(.v26)],
    products: [.library(name: "APIClient", targets: ["APIClient"])],
    dependencies: [
        .package(path: "../Core"),
        .package(url: "https://github.com/apple/swift-openapi-generator", from: "1.10.0"),
        .package(url: "https://github.com/apple/swift-openapi-runtime", from: "1.8.0"),
        .package(url: "https://github.com/apple/swift-openapi-urlsession", from: "1.1.0"),
        .package(url: "https://github.com/apple/swift-http-types", from: "1.4.0"),
    ],
    targets: [
        .target(
            name: "APIClient",
            dependencies: [
                "Core",
                .product(name: "OpenAPIRuntime", package: "swift-openapi-runtime"),
                .product(name: "OpenAPIURLSession", package: "swift-openapi-urlsession"),
                .product(name: "HTTPTypes", package: "swift-http-types"),
            ],
            plugins: [.plugin(name: "OpenAPIGenerator", package: "swift-openapi-generator")]
        ),
        .testTarget(
            name: "APIClientTests",
            dependencies: [
                "APIClient",
                .product(name: "OpenAPIRuntime", package: "swift-openapi-runtime"),
                .product(name: "HTTPTypes", package: "swift-http-types"),
            ]
        ),
    ]
)

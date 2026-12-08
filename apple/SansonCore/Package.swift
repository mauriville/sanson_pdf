// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "SansonCore",
    platforms: [.macOS(.v14)],
    products: [.library(name: "SansonCore", targets: ["SansonCore"])],
    targets: [
        .binaryTarget(
            name: "sanson_ffiFFI",
            path: "Generated/sanson_ffiFFI.xcframework"
        ),
        .target(
            name: "SansonCore",
            dependencies: ["sanson_ffiFFI"],
            path: "Generated/Swift"
        ),
        .testTarget(name: "SansonCoreTests", dependencies: ["SansonCore"]),
    ]
)

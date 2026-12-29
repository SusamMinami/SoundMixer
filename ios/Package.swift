// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "Scanner",
    platforms: [.iOS(.v16), .macOS(.v13)],
    products: [.library(name: "Scanner", targets: ["Scanner"])],
    targets: [
        .target(name: "Scanner", path: "Scanner"),
        .testTarget(name: "ScannerTests", dependencies: ["Scanner"], path: "Tests")
    ]
)

// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "RenderOracle",
    dependencies: [.package(name: "Loom", path: "../../../..")],
    targets: [
        .executableTarget(
            name: "RenderOracle",
            dependencies: [.product(name: "LoomRenderer", package: "Loom"), .product(name: "CLoomHost", package: "Loom")],
            path: ".",
            exclude: ["clips.tsv", "display-mix.tsv", "edges.tsv", "gradients.tsv", "layers.tsv", "linear-mix.tsv", "masks.tsv", "nested-mix.tsv", "paint.tsv", "paths.tsv", "resources.tsv", "rings.tsv", "runtime.tsv", "scaled.tsv", "tiles.tsv", "tints.tsv", "turns.tsv"],
            sources: ["main.swift"],
            linkerSettings: [.linkedLibrary("loom_gpui")]
        )
    ]
)

@testable import Loom3D

func writePrimitives(_ writer: inout CompareWriter, _ rng: inout CompareRNG) throws {
    let shapes: [(String, () -> MeshData)] = [
        ("box", Primitives.box),
        ("card", Primitives.card),
        ("plane", Primitives.plane),
        ("grid-min", { Primitives.cardGrid(Int.min) }),
        ("grid-small", { Primitives.cardGrid(2) }),
        ("grid-default", { Primitives.cardGrid(40) }),
        ("grid-max", { Primitives.cardGrid(128) }),
        ("grid-clamped", { Primitives.cardGrid(Int.max) }),
        ("sphere-default", { Primitives.sphere() }),
        ("sphere-min", { Primitives.sphere(segments: 3, rings: 2) }),
        ("sphere-seam", { Primitives.sphere(segments: 4, rings: 2) }),
        ("sphere-max", { Primitives.sphere(segments: 256, rings: 256) }),
        ("sphere-segments-low", { Primitives.sphere(segments: 2, rings: 2) }),
        ("sphere-segments-high", { Primitives.sphere(segments: 257, rings: 2) }),
        ("sphere-rings-low", { Primitives.sphere(segments: 3, rings: 1) }),
        ("sphere-rings-high", { Primitives.sphere(segments: 3, rings: 257) }),
        ("cylinder-default", { Primitives.cylinder() }),
        ("cylinder-min", { Primitives.cylinder(segments: 3) }),
        ("cylinder-seam", { Primitives.cylinder(segments: 4) }),
        ("cylinder-max", { Primitives.cylinder(segments: 256) }),
        ("cylinder-empty-low", { Primitives.cylinder(segments: 2) }),
        ("cylinder-empty-high", { Primitives.cylinder(segments: 257) }),
    ]
    for (name, make) in shapes {
        try writePrimitiveMesh(&writer, name, make())
    }

    let palette = [0, 0x89ab_cdef, 0x0012_3456]
    let fullPalette = (0..<64).map { Int(UInt32($0) &* 0x9e37_79b1) }
    let voxelCases: [(String, [Int], [Int], String, Float)] = [
        ("voxels-plain", [2, 1, 2], palette, "ABAB", 1.0),
        ("voxels-rle", [2, 2, 2], palette, "0A2B3CBA", .nan),
        ("voxels-transparent", [1, 1, 1], [0], "A", 0.0),
        ("voxels-dangling-run", [1, 1, 1], palette, "B2", 100.0),
        ("voxels-short", [1, 1, 2], palette, "B", 1.0),
        ("voxels-empty", [1, 1, 1], palette, "", 1.0),
        ("voxels-run-too-long", [1, 1, 1], palette, "2B", 1.0),
        ("voxels-saturated-run", [4, 1, 1], palette, "9999999999999999999999999999999B", 1.0),
        ("voxels-byte-limit", [1, 1, 1], palette, "0000001B", Float(bitPattern: 1)),
        ("voxels-too-many-bytes", [1, 1, 1], palette, "00000001B", 1.0),
        ("voxels-max-grid", [64, 64, 64], palette, "262144B", 101.0),
        ("voxels-zero-size", [1, 0, 1], palette, "B", 1.0),
        ("voxels-side-too-long", [65, 1, 1], palette, "65B", 1.0),
        ("voxels-empty-palette", [1, 1, 1], [], "A", 1.0),
        ("voxels-too-many-colors", [1, 1, 1], Array(repeating: 0, count: 65), "A", 1.0),
        ("voxels-last-palette-code", [2, 1, 1], fullPalette, "2\u{7f}", .infinity),
        ("voxels-punctuation-code", [1, 1, 1], fullPalette, "[", -1.0),
        ("voxels-index-too-large", [1, 1, 1], palette, "D", 1.0),
        ("voxels-space", [2, 1, 1], palette, "A B", 1.0),
        ("voxels-non-ascii", [1, 1, 1], fullPalette, "é", 1.0),
        ("voxels-invalid-utf8", [1, 1, 1], fullPalette, String(decoding: [0x80], as: UTF8.self), 1.0),
        ("voxels-negative-zero-scale", [1, 1, 1], palette, "C", -0.0),
        ("voxels-negative-infinite-scale", [1, 1, 1], palette, "C", -.infinity),
    ]
    for (name, size, colors, grid, scale) in voxelCases {
        let source = Value3DSource(size: size, palette: colors, grid: grid, scale: scale)
        try writePrimitiveVoxels(&writer, name, VoxelModel(source))
    }
    let rawPalette = fullPalette.map(UInt32.init)
    let raw = VoxelModel(sx: 1, sy: 2, sz: 2, cells: [63, 1, 0, 32], palette: rawPalette, scale: 0.25)
    try writePrimitiveVoxels(&writer, "voxels-raw", raw)
    let invalid = VoxelModel(sx: 1, sy: 1, sz: 1, cells: [64], palette: rawPalette, scale: 1.0)
    try writePrimitiveVoxels(&writer, "voxels-raw-invalid", invalid)

    for index in 0..<16 {
        let segments = 3 + Int(rng.nextUInt32() % 254)
        let rings = 2 + Int(rng.nextUInt32() % 31)
        let cells = Int(rng.nextUInt32() % 29) - 3
        try writePrimitiveMesh(&writer, "random-\(index).sphere", Primitives.sphere(segments: segments, rings: rings))
        try writePrimitiveMesh(&writer, "random-\(index).cylinder", Primitives.cylinder(segments: segments))
        try writePrimitiveMesh(&writer, "random-\(index).grid", Primitives.cardGrid(cells))

        let size = (0..<3).map { _ in 1 + Int(rng.nextUInt32() % 8) }
        let palette = (0..<64).map { _ in Int(rng.nextUInt32()) }
        let scale = rng.unitFloat() * 120.0
        var grid: [UInt8] = []
        var remaining = size.reduce(1, *)
        while remaining != 0 {
            let run = min(1 + Int(rng.nextUInt32() % 12), remaining)
            let code = 65 + UInt8(rng.nextUInt32() % 63)
            if run > 1 {
                grid.append(contentsOf: String(run).utf8)
            }
            grid.append(code)
            remaining -= run
        }
        let source = Value3DSource(size: size, palette: palette, grid: String(decoding: grid, as: UTF8.self), scale: scale)
        try writePrimitiveVoxels(&writer, "random-\(index).voxels", VoxelModel(source))
    }
}

private func writePrimitiveMesh(_ writer: inout CompareWriter, _ name: String, _ mesh: MeshData) throws {
    try writer.mesh(name, mesh)
    try writer.word("\(name).triangles", UInt32(mesh.triangles))
    try writer.word("\(name).valid", mesh.isValidForUpload ? 1 : 0)
}

private func writePrimitiveVoxels(_ writer: inout CompareWriter, _ name: String, _ model: VoxelModel?) throws {
    try writer.word("\(name).present", model == nil ? 0 : 1)
    guard let model else { return }
    let (sx, sy, sz) = (model.sx, model.sy, model.sz)
    let probes = [
        (0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1),
        (sx - 1, sy - 1, sz - 1),
        (-1, 0, 0), (0, -1, 0), (0, 0, -1), (sx, 0, 0), (0, sy, 0), (0, 0, sz),
    ]
    try writer.words("\(name).size", [UInt32(sx), UInt32(sy), UInt32(sz)])
    try writer.words("\(name).cells", model.cells.lazy.map(UInt32.init))
    try writer.words("\(name).palette", model.palette)
    try writer.floats("\(name).scale", [model.scale])
    try writer.words("\(name).probes", probes.map { x, y, z in UInt32(model.at(x, y, z)) })
}

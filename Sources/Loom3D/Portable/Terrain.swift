import Loom3DPhysics
import LoomCore
import LoomBridge
import LoomSIMD

enum TerrainOperation {
    static let noise: UInt32 = 0
    static let noiseMap: UInt32 = 1
    static let surface: UInt32 = 2
    static let color: UInt32 = 3
    static let sculpt: UInt32 = 4
    static let indices: UInt32 = 5
    static let mesh: UInt32 = 8
    static let smoothPage: UInt32 = 9
    static let smoothTile: UInt32 = 10
    static let edit: UInt32 = 11
    static let editedRows: UInt32 = 12
    static let meshEntries: UInt32 = 13
}

struct TerrainNoise {
    let seed: UInt32
    let amplitude: Float
    let scale: Float
    let octaves: Int

    private var bridgeInput: [UInt32] {
        [seed, amplitude.bitPattern, scale.bitPattern, UInt32(clamping: octaves)]
    }

    func height(_ x: Float, _ z: Float) -> Float {
        var result: [UInt32] = [0]
        _ = Loom3DBridge.fill(TerrainOperation.noise, bridgeInput + [x.bitPattern, z.bitPattern], into: &result)
        return Float(bitPattern: result[0])
    }

    func heights(width: Int, depth: Int, cell: Float) -> [Float] {
        let dimensions = 0...LoomTerrainLimits.cells(.app)
        guard dimensions.contains(width), dimensions.contains(depth) else { return [] }
        let count = (width + 1) * (depth + 1)
        var result = [Float](repeating: 0, count: count)
        guard Loom3DBridge.fillFloats(TerrainOperation.noiseMap,
            bridgeInput + [UInt32(width), UInt32(depth), cell.bitPattern], into: &result) else {
            return [Float](repeating: 0, count: count)
        }
        return result
    }
}

struct TerrainGrid {
    enum Source {
        case flat(Float)
        case grid([Value])
        case noise(TerrainNoise)
    }

    static let chunkSide = P3HeightSamples.patchSide
    let width: Int
    let depth: Int
    let cell: Float
    let step: Float
    let blocks: Bool
    let source: Source
    let stops: [(height: Float, rgb: F3)]
    let steep: F3?
    let bridgeInput: [UInt32]
    var samples: P3HeightSamples?

    static func bounded(_ value: Value?, _ fallback: Double, _ range: ClosedRange<Double>) -> Double {
        guard let d = value?.asDouble, d.isFinite else { return fallback }
        return max(range.lowerBound, min(range.upperBound, d))
    }

    init(_ record: LoomRecord, trust: LoomTrust, prepare: Bool = true) {
        let limit = Double(LoomTerrainLimits.cells(trust))
        let height = record["height"]?.asRecord
        let rows = height?["_0"]?.asList
        let dims = record["size"]?.asList
        func dimension(_ index: Int, _ samples: Int?) -> Int {
            let fallback = min(limit, Double(max(1, (samples ?? 33) - 1)))
            return Int(Self.bounded(dims.flatMap { index < $0.count ? $0[index] : nil }, fallback, 1...limit))
        }
        width = dimension(0, rows?.first?.asList?.count)
        depth = dimension(1, rows?.count)
        cell = Float(Self.bounded(record["cell"], 1, LoomTerrainLimits.spacing))
        step = Float(Self.bounded(record["step"], 0.5, LoomTerrainLimits.spacing))
        blocks = record["style"]?.asString == "blocks"
        switch height?["case"]?.asString {
        case "grid": source = .grid(rows ?? [])
        case "noise":
            let seed = Int32(Self.bounded(height?["seed"], 0, Double(Int32.min)...Double(Int32.max)))
            source = .noise(TerrainNoise(seed: UInt32(bitPattern: seed),
                amplitude: Float(Self.bounded(height?["amplitude"], 1, LoomTerrainLimits.amplitude)),
                scale: Float(Self.bounded(height?["scale"], 16, LoomTerrainLimits.wavelength)),
                octaves: Int(Self.bounded(height?["octaves"], 4, 1...8))))
        default: source = .flat(Float(Self.bounded(height?["_0"], 0, LoomTerrainLimits.elevation)))
        }
        var colors: [Float: UInt32] = [:]
        for stop in (record["colors"]?.asList ?? []).prefix(LoomTerrainLimits.stops) {
            guard let pair = stop.asList, pair.count == 2, let h = pair[0].asDouble, h.isFinite else { continue }
            colors[Float(Self.bounded(pair[0], 0, LoomTerrainLimits.elevation))] = Scene3DModel.color(pair[1], 0xFFFF_FFFF)
        }
        let sorted = colors.sorted { $0.key < $1.key }
        let steepColor = record["steep"].map { Scene3DModel.color($0, 0xFFFF_FFFF) }
        stops = sorted.map { ($0.key, Scene3DModel.rgb($0.value)) }
        steep = steepColor.map(Scene3DModel.rgb)
        let flags: UInt32 = (blocks ? 1 : 0) | (steepColor == nil ? 0 : 2)
        bridgeInput = [UInt32(width), UInt32(depth), cell.bitPattern, step.bitPattern, flags,
                       steepColor ?? 0, UInt32(sorted.count)] + sorted.flatMap { [$0.key.bitPattern, $0.value] }
        if prepare { useHeights(makeHeights()) }
    }

    var chunksX: Int { (width + Self.chunkSide - 1) / Self.chunkSide }
    var chunksZ: Int { (depth + Self.chunkSide - 1) / Self.chunkSide }
    var originX: Float { -Float(width) * cell * 0.5 }
    var originZ: Float { -Float(depth) * cell * 0.5 }

    var preparesInBackground: Bool {
        if case .flat = source { return false }
        return width * depth > 4096
    }

    func makeHeights() -> [Float] {
        let columns = width + 1
        let count = columns * (depth + 1)
        switch source {
        case let .flat(h): return Array(repeating: h, count: count)
        case let .noise(noise):
            return noise.heights(width: width, depth: depth, cell: cell)
        case let .grid(rows):
            var heights = [Float](repeating: 0, count: count)
            for (z, value) in rows.prefix(depth + 1).enumerated() {
                guard let row = value.asList else { continue }
                for (x, h) in row.prefix(columns).enumerated() {
                    heights[z * columns + x] = Float(Self.bounded(h, 0, LoomTerrainLimits.elevation))
                }
            }
            return heights
        }
    }

    mutating func useHeights(_ heights: [Float]) {
        guard heights.count == (width + 1) * (depth + 1) else { return }
        samples = P3HeightSamples(heights, columns: width + 1, rows: depth + 1, step: blocks ? step : 0)
    }

    func raw(_ x: Int, _ z: Int) -> Float {
        samples!.heights[z * (width + 1) + x]
    }

    func elevation(_ h: Float) -> Float { blocks ? (h / step).rounded() * step : h }

    func sample(_ x: Int, _ z: Int) -> Float { elevation(raw(x, z)) }

    func point(_ x: Int, _ h: Float, _ z: Int) -> F3 {
        F3(originX + Float(x) * cell, h, originZ + Float(z) * cell)
    }

    func color(_ h: Float, up: Float) -> UInt32 {
        var result: [UInt32] = [.max]
        _ = Loom3DBridge.fill(TerrainOperation.color, bridgeInput + [h.bitPattern, up.bitPattern], into: &result)
        return result[0]
    }

    func surface(_ x: Float, _ z: Float) -> (height: Float, normal: F3)? {
        guard let samples else { return nil }
        var result = [UInt32](repeating: 0, count: 4)
        guard Loom3DBridge.fill(TerrainOperation.surface, bridgeInput + [x.bitPattern, z.bitPattern], samples.heights,
                               into: &result) else { return nil }
        return (Float(bitPattern: result[0]), F3(Float(bitPattern: result[1]), Float(bitPattern: result[2]), Float(bitPattern: result[3])))
    }

    mutating func sculpt(x: Float, z: Float, radius: Float, amount: Float, transform: M4) -> Set<Int> {
        guard x.isFinite, z.isFinite, radius.isFinite, radius > 0, amount.isFinite, amount != 0 else { return [] }
        let up = transform.columns.1
        let scaleY = simd_length(F3(up.x, up.y, up.z))
        guard scaleY.isFinite, scaleY > 0 else { return [] }
        let bounds = M3D.transformBounds(transform, F3(originX, -1100, originZ), F3(-originX, 1100, -originZ))
        let local = M3D.transformBounds(transform.inverse, F3(x - radius, bounds.0.y, z - radius), F3(x + radius, bounds.1.y, z + radius))
        guard let samples else { return [] }
        let (a, b, c, d) = transform.columns
        let brush = [x, z, radius, amount, scaleY, local.0.x, local.0.z, local.1.x, local.1.z,
                     a.x, b.x, c.x, d.x, a.z, b.z, c.z, d.z].map(\.bitPattern)
        guard let words = Loom3DBridge.words(TerrainOperation.sculpt, bridgeInput + brush, samples.heights),
              let dirtyCount = words.first, Int(dirtyCount) < words.count else { return [] }
        let end = words.count - Int(dirtyCount)
        guard (end - 1).isMultiple(of: 2) else { return [] }
        for offset in stride(from: 1, to: end, by: 2) {
            samples.setHeight(Float(bitPattern: words[offset + 1]), at: Int(words[offset]))
        }
        return Set(words[end...].map(Int.init))
    }
}

import LoomBridge
import LoomSIMD

struct TerrainTile {
    let grid: TerrainGrid
    let x: Range<Int>
    let z: Range<Int>
    private let chunk: UInt32
    private static let entryWords = 8
    private static let meshEntryWords = entryWords + 2

    init(_ grid: TerrainGrid, chunk: Int) {
        self.grid = grid
        self.chunk = UInt32(chunk)
        let side = TerrainGrid.chunkSide
        let left = (chunk % grid.chunksX) * side, back = (chunk / grid.chunksX) * side
        x = left..<min(left + side, grid.width)
        z = back..<min(back + side, grid.depth)
    }

    private var input: [UInt32] { grid.bridgeInput + [chunk] }

    func height(_ i: Int, _ j: Int) -> Float {
        grid.sample(min(max(i, 0), grid.width), min(max(j, 0), grid.depth))
    }

    func mesh() -> MeshData {
        MeshData.bridgeMesh(Loom3DBridge.words(TerrainOperation.mesh, input, grid.samples!.heights))
    }

    static let fullIndices = Loom3DBridge.words(TerrainOperation.indices, [0]) ?? []
    static let stripIndices = (Loom3DBridge.words(TerrainOperation.indices, [1]) ?? []).map(UInt16.init)
    static let quadIndices = (Loom3DBridge.words(TerrainOperation.indices, [2]) ?? []).map(UInt16.init)

    var fullSmooth: Bool {
        !grid.blocks && x.count == TerrainGrid.chunkSide && z.count == TerrainGrid.chunkSide
    }

    private static func packedWordCount(_ width: Int, _ depth: Int) -> Int {
        width + depth + 5 * ((width * depth + 1) / 2)
    }

    static let smoothWordCount = packedWordCount(TerrainGrid.chunkSide + 1, TerrainGrid.chunkSide + 1)

    private static func packedEntry(_ words: [UInt32], at offset: Int) -> MeshEntry {
        func vector(_ i: Int) -> F3 {
            F3(Float(bitPattern: words[i]), Float(bitPattern: words[i + 1]), Float(bitPattern: words[i + 2]))
        }
        return MeshEntry(lo: vector(offset), hi: vector(offset + 3), triangles: Int(words[offset + 6]))
    }

    func blockEntry() -> MeshEntry {
        Self.entries(grid, [Int(chunk)], heights: grid.samples!.heights).first?.entry ?? MeshEntry(MeshData())
    }

    func appendSmooth(to words: inout [UInt32]) -> MeshEntry {
        let count = Self.packedWordCount(x.count + 1, z.count + 1)
        var result = [UInt32](repeating: 0, count: count + Self.entryWords)
        guard Loom3DBridge.fill(TerrainOperation.smoothTile, input, grid.samples!.heights,
                               into: &result) else { return MeshEntry(MeshData()) }
        words.append(contentsOf: result[..<count])
        return Self.packedEntry(result, at: count)
    }

    func changedSmoothRows(original: [Float], _ visit: (Range<Int>) -> Void) {
        guard let ranges = Loom3DBridge.words(TerrainOperation.editedRows, input, grid.samples!.heights,
                                               original: original), ranges.count.isMultiple(of: 2) else { return }
        for i in stride(from: 0, to: ranges.count, by: 2) {
            let first = Int(ranges[i]), end = Int(ranges[i + 1])
            if first < end { visit(first..<end) }
        }
    }

    func appendEdit(original: [Float], source: UInt32, packed: [UInt32], offset: Int, to edits: inout [UInt32]) {
        guard offset >= 0, offset <= packed.count - Self.smoothWordCount,
              let patch = Loom3DBridge.words(TerrainOperation.edit,
                input + [source] + packed[offset..<(offset + Self.smoothWordCount)], grid.samples!.heights,
                original: original) else { return }
        edits.append(contentsOf: patch)
    }

    static func smoothPage(_ grid: TerrainGrid, _ indices: [Int], heights: [Float],
                           base: TerrainBaseVertices? = nil, offsets: [UInt32] = [], original: [Float] = [])
        -> [(index: Int, entry: MeshEntry)] {
        guard !indices.isEmpty else { return [] }
        let count = indices.count * entryWords
        var words: [UInt32], edited = false
        if base != nil && offsets.count == indices.count,
           var result = Loom3DBridge.words(TerrainOperation.smoothPage,
              grid.bridgeInput + zip(indices, offsets).flatMap { [UInt32($0.0), $0.1] }, heights, original: original),
           let mode = result.last, mode <= 1, result.count > count + 1 {
            edited = result.removeLast() == 1
            words = result
        } else {
            words = [UInt32](repeating: 0, count: indices.count * smoothWordCount + count)
            guard Loom3DBridge.fill(TerrainOperation.smoothPage, grid.bridgeInput + indices.map(UInt32.init), heights,
                                   into: &words) else {
                guard indices.count > 1 else { return [] }
                return indices.enumerated().flatMap { slot, index in
                    smoothPage(grid, [index], heights: heights, base: base,
                               offsets: offsets.count == indices.count ? [offsets[slot]] : [], original: original)
                }
            }
        }
        let start = words.count - count
        let tileSize = edited ? TerrainGrid.chunkSide + 2 : smoothWordCount
        guard edited || start == indices.count * tileSize else { return [] }
        let page = MeshEntry(lo: .zero, hi: .zero, triangles: TerrainGrid.chunkSide * TerrainGrid.chunkSide * 2)
        page.geometry = .smoothPage
        if edited { page.terrainBase = base }
        var tiles: [(index: Int, entry: MeshEntry)] = []
        tiles.reserveCapacity(indices.count)
        for (slot, index) in indices.enumerated() {
            let offset = start + slot * entryWords
            let vertexOffset = words[offset + 7]
            guard Int(vertexOffset) <= start - tileSize else { return [] }
            let entry = packedEntry(words, at: offset)
            entry.vertexOffset = vertexOffset
            entry.terrainPage = page
            tiles.append((index, entry))
        }
        words.removeLast(count)
        page.terrainWords = words
        return tiles
    }

    static func entries(_ grid: TerrainGrid, _ indices: [Int], heights: [Float]) -> [(index: Int, entry: MeshEntry)] {
        let headerSize = indices.count * meshEntryWords
        guard !indices.isEmpty else { return [] }
        guard let words = Loom3DBridge.words(TerrainOperation.meshEntries, grid.bridgeInput + indices.map(UInt32.init),
                                             heights), words.count >= headerSize else {
            guard indices.count > 1 else { return [] }
            return indices.flatMap { entries(grid, [$0], heights: heights) }
        }
        return indices.enumerated().compactMap { slot, index in
            let offset = slot * meshEntryWords
            let start = Int(words[offset + meshEntryWords - 1])
            let size = Int(words[offset + 1])
            guard start >= headerSize, start <= words.count, size <= words.count - start else { return nil }
            let payload = words[start..<(start + size)]
            let entry: MeshEntry
            switch words[offset] {
            case 1:
                entry = packedEntry(words, at: offset + 2)
                entry.geometry = .blockQuads
                entry.terrainWords = Array(payload)
            case 0:
                entry = MeshEntry(MeshData.bridgeMesh(payload))
                entry.geometry = .terrain
            default:
                return nil
            }
            return (index, entry)
        }
    }
}

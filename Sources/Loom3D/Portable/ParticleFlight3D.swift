import LoomBridge
import LoomSIMD

struct ParticleCard3D {
    var centre: F3
    var across: F3
    var along: F3
    var color: F3
    var code: UInt8
    var isNarrow: Bool
}

extension Array where Element == UInt32 {
    @inline(__always)
    func particleVector(_ offset: Int) -> F3 {
        F3(Float(bitPattern: self[offset]), Float(bitPattern: self[offset + 1]), Float(bitPattern: self[offset + 2]))
    }

    mutating func appendParticleVector(_ vector: F3) {
        append(vector.x.bitPattern)
        append(vector.y.bitPattern)
        append(vector.z.bitPattern)
    }

    mutating func appendParticleTime(_ time: Double) {
        append(UInt32(truncatingIfNeeded: time.bitPattern))
        append(UInt32(time.bitPattern >> 32))
    }

    fileprivate mutating func appendParticleFrame(time: Double, eye: F3, right: F3, up: F3) {
        appendParticleTime(time)
        appendParticleVector(eye)
        appendParticleVector(right)
        appendParticleVector(up)
    }

    fileprivate mutating func appendParticleSystem(_ system: ParticlesGPU) {
        func floats(_ v: F4) { integers(SIMD4(v.x.bitPattern, v.y.bitPattern, v.z.bitPattern, v.w.bitPattern)) }
        func integers(_ v: SIMD4<UInt32>) {
            append(v.x)
            append(v.y)
            append(v.z)
            append(v.w)
        }
        floats(system.box)
        floats(system.boxSize)
        floats(system.velocityLow)
        floats(system.velocityHigh)
        floats(system.accel)
        floats(system.life)
        floats(system.size)
        floats(system.colorStart)
        floats(system.colorEnd)
        floats(system.spin)
        floats(system.grid)
        floats(system.wind)
        integers(system.codes)
        integers(system.splashCodes)
        integers(system.counts)
    }
}

final class ParticleStep3D {
    fileprivate static let cardWords = 13
    private var input: [UInt32] = []
    private var output: [UInt32] = []
    private var remaining = 0
    private var systems = 0
    private var cards = 0
    private var splashCards = 0

    var bytes: Int { (input.capacity + output.capacity) * MemoryLayout<UInt32>.stride }

    func begin(time: Double, eye: F3, right: F3, up: F3) {
        input.removeAll(keepingCapacity: true)
        input.appendParticleFrame(time: time, eye: eye, right: right, up: up)
        remaining = ParticlesSpec3D.maxCount
        systems = 0
        cards = 0
        splashCards = 0
    }

    func append(_ system: ParticlesGPU) {
        let count = Int(min(UInt32(remaining), system.counts.y))
        guard count > 0, systems < ParticlesSpec3D.maxSystems else { return }
        remaining -= count
        systems += 1
        cards += count
        if system.grid.w > 0.5 { splashCards += count * Int(min(3, system.counts.z & 255)) }
        input.appendParticleSystem(system)
    }

    func forEachCard(heights: ParticleHeights3D?, _ body: (ParticleCard3D, _ isLit: Bool) -> Void) {
        guard cards > 0 else { return }
        let count = 1 + (cards + (heights == nil ? 0 : splashCards)) * Self.cardWords
        if output.count < count { output = [UInt32](repeating: 0, count: count) }
        if Loom3DBridge.fill(200, input, heights?.heights ?? [], into: &output, count: count) {
            Self.readCards(output, length: count, body)
        }
    }

    @inline(__always)
    fileprivate static func readCards(_ words: [UInt32], length: Int, _ body: (ParticleCard3D, Bool) -> Void) {
        guard length > 0, length <= words.count, let count = Int(exactly: words[0]), count <= (length - 1) / cardWords else { return }
        let end = 1 + count * cardWords
        for i in stride(from: 1, to: end, by: cardWords) {
            let flags = words[i + 12]
            let card = ParticleCard3D(centre: words.particleVector(i), across: words.particleVector(i + 3), along: words.particleVector(i + 6),
                                      color: words.particleVector(i + 9), code: UInt8(truncatingIfNeeded: flags), isNarrow: flags & 256 != 0)
            body(card, flags & 512 != 0)
        }
    }
}

struct ParticleFlight3D {
    static let narrowShare: Float = 0.35
    private let input: [UInt32]
    let system: ParticlesGPU
    let heights: ParticleHeights3D?

    init(_ system: ParticlesGPU, heights: ParticleHeights3D?, time: Double, eye: F3, right: F3, up: F3) {
        var input: [UInt32] = []
        input.reserveCapacity(72)
        input.appendParticleFrame(time: time, eye: eye, right: right, up: up)
        input.append(0)
        input.appendParticleSystem(system)
        self.input = input
        self.system = system
        self.heights = system.grid.w > 0.5 ? heights : nil
    }

    var count: Int { Int(system.counts.y) }
    var splashes: Int { Int(system.counts.z & 255) }

    struct Particle {
        var hash: UInt32
        var life: Float
        var age: Float
        var start: F3
        var velocity: F3
        var phase: Float
        var landing: Float?
    }

    private func fill(_ op: UInt32, _ index: Int, diagnostic: Bool = false, extra: [UInt32] = [], into result: inout [UInt32]) -> Bool {
        guard (0..<ParticlesSpec3D.maxCount).contains(index) else { return false }
        var words = input
        words[11] = UInt32(index)
        if diagnostic { words[words.count - 3] = max(system.counts.y, UInt32(index + 1)) }
        words.append(contentsOf: extra)
        return Loom3DBridge.fill(op, words, heights?.heights ?? [], into: &result)
    }

    func particle(_ index: Int) -> Particle {
        var result = [UInt32](repeating: 0, count: 10)
        _ = fill(202, index, diagnostic: true, into: &result)
        return Particle(hash: result[0], life: Float(bitPattern: result[1]), age: Float(bitPattern: result[2]),
                        start: result.particleVector(3), velocity: result.particleVector(6), phase: Float(bitPattern: result[9]), landing: nil)
    }

    private func probe(_ particle: Particle, at age: Float) -> [UInt32] {
        var words = [particle.hash, particle.life.bitPattern, particle.age.bitPattern]
        words.appendParticleVector(particle.start)
        words.appendParticleVector(particle.velocity)
        words.append(particle.phase.bitPattern)
        words.append(age.bitPattern)
        var result = [UInt32](repeating: 0, count: 7)
        if !fill(208, 0, diagnostic: true, extra: words, into: &result) { result[0] = Float(-1).bitPattern }
        return result
    }

    func position(_ p: Particle, at age: Float) -> F3 { probe(p, at: age).particleVector(1) }
    func velocity(_ p: Particle, at age: Float) -> F3 { probe(p, at: age).particleVector(4) }
    func landing(_ p: Particle) -> Float? {
        let time = Float(bitPattern: probe(p, at: p.age)[0])
        return time < 0 ? nil : time
    }

    func forEachCard(_ index: Int, _ body: (ParticleCard3D) -> Void) {
        let capacity = 1 + (heights == nil ? 0 : splashes)
        var result = [UInt32](repeating: 0, count: 1 + capacity * ParticleStep3D.cardWords)
        if fill(201, index, into: &result) { ParticleStep3D.readCards(result, length: result.count) { card, _ in body(card) } }
    }

    private static func rng(_ kind: UInt32, _ a: UInt32, _ b: UInt32) -> UInt32 {
        var result = [UInt32(0)]
        _ = Loom3DBridge.fill(207, [kind, a, b], into: &result)
        return result[0]
    }

    static func hash(_ x: Int, _ y: UInt32) -> UInt32 { rng(0, UInt32(truncatingIfNeeded: x), y) }
    static func random(_ hash: UInt32, _ salt: UInt32) -> Float { Float(bitPattern: rng(1, hash, salt)) }
}

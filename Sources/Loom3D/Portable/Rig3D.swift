import Foundation
import LoomBridge
import LoomSIMD
import LoomCore

struct RigFootIK: Equatable {
    var feet: [String] = []
    var weight: Float = 1
    var maxStep: Float = 0.45
    var align = true
    var events = true
    var tilt: Float = 35
    var dust: UInt32?
}

struct RigLookAt: Equatable {
    var point: F3?
    var node: String?
    var joints: [String] = ["head", "neck"]
    var eyes: [String] = []
    var weight: Float = 1
    var limits = SIMD2<Float>(70, 40)
    var smoothing: Float = 0.15
}

struct RigSpring: Equatable {
    var joints: [String] = []
    var stiffness: Float = 0.6
    var damping: Float = 0.2
    var gravity = F3(0, -0.6, 0)
    var sceneWind = false
    var wind = F3.zero
}

struct RigLocomotion: Equatable {
    var walk = ""
    var run: String?
    var idle: String?
    var speeds = SIMD2<Float>(1.2, 2.8)
    var lean: Float = 1
    var leanJoint: String?
    var face = false
    var turn: Float = 10
    var blend: Float = 0.25
}

struct RigSpec: Equatable {
    var footIK: RigFootIK?
    var lookAt: RigLookAt?
    var springs: [RigSpring] = []
    var locomotion: RigLocomotion?

    static let maxFeet = 4
    static let maxChains = 8
    static let maxChainJoints = 12
    static let maxLookJoints = 4

    static func float(_ v: Value?, _ fallback: Float, _ range: ClosedRange<Float>) -> Float {
        guard let d = v?.asDouble, d.isFinite else { return fallback }
        return Float(d).clamped(range)
    }

    static func names(_ v: Value?, limit: Int) -> [String] {
        if let s = v?.asString, !s.isEmpty { return [String(s.prefix(64))] }
        return (v?.asList ?? []).prefix(limit).compactMap { $0.asString.map { String($0.prefix(64)) } }.filter { !$0.isEmpty }
    }

    static func vector(_ v: Value?) -> F3? {
        guard let l = v?.asList, l.count == 3, let x = l[0].asDouble, let y = l[1].asDouble, let z = l[2].asDouble,
              x.isFinite, y.isFinite, z.isFinite else { return nil }
        return F3(Float(x), Float(y), Float(z)).clamped(lowerBound: F3(repeating: -1e5), upperBound: F3(repeating: 1e5))
    }

    static func record(_ v: Value?, positional: String) -> LoomRecord? {
        guard let v, v != .null else { return nil }
        if case let .record(r) = v { return r }
        return LoomRecord([positional: v])
    }

    static func parse(_ r: LoomRecord) -> RigSpec? {
        var spec = RigSpec()
        if let f = record(r["footIK"], positional: "feet") {
            var ik = RigFootIK()
            ik.feet = names(f["feet"] ?? f["_0"], limit: maxFeet)
            ik.weight = float(f["weight"], 1, 0...1)
            ik.maxStep = float(f["maxStep"], 0.45, 0...5)
            if let a = f["align"] { ik.align = a.isTruthy }
            if let e = f["events"] { ik.events = e.isTruthy }
            if let d = f["dust"], d != .null, d != .bool(false) { ik.dust = SceneColor3D.packed(d, 0xFF8A_B4C9) }
            ik.tilt = float(f["tilt"], 35, 0...80)
            if !ik.feet.isEmpty { spec.footIK = ik }
        }
        if let l = record(r["lookAt"], positional: "target") {
            var look = RigLookAt()
            let target = l["target"] ?? l["_0"]
            look.point = vector(target)
            look.node = target?.asString.map { String($0.prefix(200)) }
            let joints = names(l["joints"], limit: maxLookJoints)
            if !joints.isEmpty { look.joints = joints }
            look.eyes = names(l["eyes"], limit: 2)
            look.weight = float(l["weight"], 1, 0...1)
            if let lim = l["limits"]?.asList, lim.count == 2 {
                look.limits = SIMD2(float(lim[0], 70, 0...179), float(lim[1], 40, 0...89))
            } else if l["limits"]?.asDouble != nil {
                let a = float(l["limits"], 70, 0...179)
                look.limits = SIMD2(a, min(a, 89))
            }
            look.smoothing = float(l["smoothing"], 0.15, 0...5)
            if look.point != nil || look.node != nil { spec.lookAt = look }
        }
        if let list = r["springs"]?.asList {
            #if DEBUG
            if list.count > maxChains { print("Loom3D: .springBones keeps \(maxChains) chains per model, got \(list.count); the rest are ignored") }
            #endif
            for item in list.prefix(maxChains) {
                guard let s = record(item, positional: "joints") else { continue }
                var chain = RigSpring()
                chain.joints = names(s["joints"] ?? s["_0"], limit: maxChainJoints)
                chain.stiffness = float(s["stiffness"], 0.6, 0...20)
                chain.damping = float(s["damping"], 0.2, 0...1)
                if let g = vector(s["gravity"]) {
                    chain.gravity = g.clamped(lowerBound: F3(repeating: -50), upperBound: F3(repeating: 50))
                } else if s["gravity"]?.asDouble != nil {
                    chain.gravity = F3(0, -float(s["gravity"], 0.6, -50...50), 0)
                }
                if let w = vector(s["wind"]) {
                    chain.wind = w.clamped(lowerBound: F3(repeating: -50), upperBound: F3(repeating: 50))
                } else if let w = s["wind"] {
                    chain.sceneWind = w.isTruthy
                }
                if chain.joints.count >= 2 { spec.springs.append(chain) }
            }
        }
        if let m = record(r["locomotion"], positional: "walk") {
            var loco = RigLocomotion()
            loco.walk = String((m["walk"] ?? m["_0"])?.asString?.prefix(64) ?? "")
            loco.run = m["run"]?.asString.map { String($0.prefix(64)) }
            loco.idle = m["idle"]?.asString.map { String($0.prefix(64)) }
            if let sp = m["speeds"]?.asList, sp.count == 2 {
                let walk = float(sp[0], 1.2, 0.05...100)
                loco.speeds = SIMD2(walk, max(walk + 0.05, float(sp[1], 2.8, 0.05...100)))
            } else if m["speeds"]?.asDouble != nil {
                let walk = float(m["speeds"], 1.2, 0.05...100)
                loco.speeds = SIMD2(walk, walk * 2.3)
            }
            if let lean = m["lean"], case let .record(lr) = lean {
                loco.lean = float(lr["amount"] ?? lr["_0"], 1, 0...3)
                loco.leanJoint = lr["joint"]?.asString
            } else {
                loco.lean = float(m["lean"], 1, 0...3)
            }
            if let f = m["face"] { loco.face = f.isTruthy }
            loco.turn = float(m["turn"], 10, 0.5...60)
            loco.blend = float(m["blend"], 0.25, 0...2)
            if !loco.walk.isEmpty { spec.locomotion = loco }
        }
        return spec.footIK == nil && spec.lookAt == nil && spec.springs.isEmpty && spec.locomotion == nil ? nil : spec
    }
}

extension F3 {
    func clamped(lowerBound: F3, upperBound: F3) -> F3 { simd_min(simd_max(self, lowerBound), upperBound) }
}

private enum RigWire {
    enum Operation: UInt32 {
        case make = 300, rebind, locomotion, release, updateSprings, prepare, finish, bindings, apply
        case normalized = 320, fromTo, point, translation, limited
    }

    static let missing = UInt32.max
    static let maxLinks = RigSpec.maxChainJoints - 1
    static let bindingWords = 3 + maxLinks * 5
    static let legWords = 10
    static let poseHeader = 6

    static func index(_ i: Int) -> UInt32 { UInt32(exactly: i) ?? missing }
    static func flag(_ value: Bool) -> UInt32 { value ? 1 : 0 }
    static func optional(_ value: Float?) -> UInt32 { value?.bitPattern ?? missing }
    static func float(_ words: [UInt32], _ offset: Int) -> Float { Float(bitPattern: words[offset]) }
    static func vector(_ words: [UInt32], _ offset: Int) -> F3 {
        F3(float(words, offset), float(words, offset + 1), float(words, offset + 2))
    }
    static func quaternion(_ words: [UInt32], _ offset: Int) -> F4 {
        F4(float(words, offset), float(words, offset + 1), float(words, offset + 2), float(words, offset + 3))
    }
}

private extension Array where Element == UInt32 {
    mutating func append(_ value: Float) { append(value.bitPattern) }
    mutating func append(vector: F3) {
        append(vector.x)
        append(vector.y)
        append(vector.z)
    }
    mutating func append(vector: F4) {
        append(vector.x)
        append(vector.y)
        append(vector.z)
        append(vector.w)
    }
    mutating func append(matrix: M4) {
        for column in 0 ..< 4 { append(vector: matrix[column]) }
    }
    mutating func append(spring: RigSpring) {
        append(spring.stiffness)
        append(spring.damping)
        append(vector: spring.gravity)
        append(RigWire.flag(spring.sceneWind))
        append(vector: spring.wind)
    }
    mutating func append(translation: F3, rotation: F4, scale: F3) {
        append(vector: translation)
        append(vector: rotation)
        append(vector: scale)
    }
}

enum RigMath {
    static let identity = simd_quatf(ix: 0, iy: 0, iz: 0, r: 1)

    static func translation(_ matrix: M4) -> F3 {
        var input: [UInt32] = []
        input.append(matrix: matrix)
        return vector(.translation, input, fallback: .zero)
    }

    static func point(_ matrix: M4, _ point: F3) -> F3 {
        var input: [UInt32] = []
        input.append(matrix: matrix)
        input.append(vector: point)
        return vector(.point, input, fallback: .zero)
    }

    static func normalized(_ value: F3, _ fallback: F3) -> F3 {
        var input: [UInt32] = []
        input.append(vector: value)
        input.append(vector: fallback)
        return vector(.normalized, input, fallback: fallback)
    }

    static func fromTo(_ from: F3, _ to: F3) -> simd_quatf {
        var input: [UInt32] = []
        input.append(vector: from)
        input.append(vector: to)
        return quaternion(.fromTo, input, fallback: identity)
    }

    static func limited(_ value: simd_quatf, maxAngle: Float) -> simd_quatf {
        var input: [UInt32] = []
        input.append(vector: value.vector)
        input.append(maxAngle)
        return quaternion(.limited, input, fallback: value)
    }

    private static func vector(_ operation: RigWire.Operation, _ input: [UInt32], fallback: F3) -> F3 {
        var output = [UInt32](repeating: 0, count: 3)
        guard Loom3DBridge.fill(operation.rawValue, input, into: &output) else { return fallback }
        return RigWire.vector(output, 0)
    }

    private static func quaternion(_ operation: RigWire.Operation, _ input: [UInt32], fallback: simd_quatf) -> simd_quatf {
        var output = [UInt32](repeating: 0, count: 4)
        guard Loom3DBridge.fill(operation.rawValue, input, into: &output) else { return fallback }
        return simd_quatf(vector: RigWire.quaternion(output, 0))
    }
}

struct RigNode3D {
    var instance: M4
    var position: F3
    var speed: Float?
}

final class CharacterRig3D {
    struct Leg {
        var foot: Int
        var knee: Int
        var hip: Int
        var name: String
        var offset: Float = 0
        var normal = F3(0, 1, 0)
        var ankle: Float = 0
        var contact = true
        var settled = false
    }

    struct Chain {
        var joints: [Int]
        var axes: [F3]
        var lengths: [Float]
        var tails: [F3] = []
        var previous: [F3] = []
        var rootWorld = F3.zero
        var spec: RigSpring
        var source: Int
    }

    struct GroundHit {
        var height: Float
        var normal: F3
    }

    private(set) var spec: RigSpec
    private var boundAsset: ObjectIdentifier?
    private var object: LoomBridgeObject?
    private var springSources: [Int] = []
    private(set) var legs: [Leg] = []
    private(set) var chains: [Chain] = []
    private var pelvisOffset: Float = 0
    private var lookYaw: Float = 0
    private var lookPitch: Float = 0
    private var lookWeight: Float = 0
    private var springClock: Float = 0
    static let springStep: Float = 1 / 120
    static let maxSpringSteps = 8

    private(set) var velocity = F3.zero
    private(set) var speed: Float = 0
    private(set) var moving = false
    private(set) var heading: Float = 0
    private(set) var yawOffset: Float = 0
    private var leanRoll: Float = 0
    private var leanPitch: Float = 0
    private var walkClip = -1
    private var runClip = -1
    private var idleClip = -1

    private var poseInput: [UInt32] = []
    private var poseOutput: [UInt32] = []
    private var queryOutput = [UInt32](repeating: 0, count: 1 + RigSpec.maxFeet * 4)
    private var hitInput: [UInt32] = []
    private var locomotionOutput = [UInt32](repeating: 0, count: 12)

    var instance = M4(diagonal: F4(1, 1, 1, 1))
    var inverse: M4 { instance.inverse }
    var pendingDt: Float = 0
    var time: Float = 0
    var sceneWind = F3.zero
    var lookTarget: F3?
    var probe: ((_ x: Float, _ z: Float, _ top: Float, _ bottom: Float) -> GroundHit?)?
    private(set) var active = false
    var footsteps: [F3] = []

    init(spec: RigSpec) { self.spec = spec }

    func update(spec next: RigSpec) {
        guard next != spec else { return }
        let springsChanged = next.springs != spec.springs
        let rebind = next.footIK?.feet != spec.footIK?.feet || next.lookAt?.joints != spec.lookAt?.joints || next.lookAt?.eyes != spec.lookAt?.eyes
            || next.springs.map(\.joints) != spec.springs.map(\.joints) || next.locomotion?.walk != spec.locomotion?.walk
            || next.locomotion?.run != spec.locomotion?.run || next.locomotion?.idle != spec.locomotion?.idle || next.locomotion?.leanJoint != spec.locomotion?.leanJoint
        spec = next
        if rebind {
            boundAsset = nil
        } else if springsChanged, boundAsset != nil, let object {
            var input: [UInt32] = []
            for source in springSources { input.append(spring: next.springs[source]) }
            var output: [UInt32] = []
            if Loom3DBridge.fill(object, RigWire.Operation.updateSprings.rawValue, input, into: &output) {
                for i in chains.indices { chains[i].spec = next.springs[chains[i].source] }
            }
        }
    }

    func bind(_ asset: Model3DAsset) {
        let id = ObjectIdentifier(asset)
        guard boundAsset != id else { return }
        boundAsset = nil
        legs = []
        chains = []
        springSources = []
        walkClip = -1
        runClip = -1
        idleClip = -1

        let skeleton = asset.skeleton
        let joints = skeleton?.joints ?? []
        func named(_ name: String) -> Int? { skeleton?.jointIndex(named: name) }
        func parent(_ j: Int) -> Int { joints.indices.contains(j) ? joints[j].parentIndex : -1 }
        if let ik = spec.footIK {
            for name in ik.feet.prefix(RigSpec.maxFeet) {
                guard let foot = named(name) else { continue }
                let knee = parent(foot), hip = parent(knee)
                guard knee >= 0, hip >= 0 else { continue }
                legs.append(Leg(foot: foot, knee: knee, hip: hip, name: joints[foot].name))
            }
        }
        let pelvisFromLeg = legs.first.map { parent($0.hip) } ?? -1
        let pelvis = pelvisFromLeg >= 0 ? pelvisFromLeg :
            (["hips", "pelvis", "Hips", "Pelvis", "mixamorig:Hips"].lazy.compactMap(named).first ?? skeleton?.order.first ?? -1)
        var root = pelvis
        while parent(root) >= 0 { root = parent(root) }
        var lean = -1
        if let loco = spec.locomotion, skeleton != nil {
            walkClip = asset.clipIndexByName[loco.walk] ?? -1
            runClip = loco.run.flatMap { asset.clipIndexByName[$0] } ?? -1
            idleClip = loco.idle.flatMap { asset.clipIndexByName[$0] } ?? -1
            let spine = ["spine_1", "spine", "spine1", "Spine", "chest", "torso", "mixamorig:Spine"]
            lean = loco.leanJoint.flatMap(named) ?? spine.lazy.compactMap(named).first ?? pelvis
        }
        let look = spec.lookAt?.joints.prefix(RigSpec.maxLookJoints).reversed().compactMap(named) ?? []
        let eyes = spec.lookAt?.eyes.prefix(2).compactMap(named) ?? []
        var paths: [[Int]] = []
        for (source, spring) in spec.springs.prefix(RigSpec.maxChains).enumerated() {
            var path: [Int] = []
            for name in spring.joints.prefix(RigSpec.maxChainJoints) {
                guard let j = named(name) else { break }
                if let last = path.last, parent(j) != last { break }
                path.append(j)
            }
            if path.count >= 2 {
                paths.append(path)
                springSources.append(source)
            }
        }
        let counts = [joints.count, pelvis, root, lean, legs.count, look.count, eyes.count, paths.count]
        var input = counts.map(RigWire.index)
        input.reserveCapacity(input.count + joints.count * 11)
        for joint in joints {
            input.append(RigWire.index(joint.parentIndex))
            input.append(translation: joint.bindTranslation, rotation: joint.bindRotation, scale: joint.bindScale)
        }
        input.append(contentsOf: legs.map { RigWire.index($0.foot) })
        input.append(contentsOf: look.map(RigWire.index))
        input.append(contentsOf: eyes.map(RigWire.index))
        for (path, source) in zip(paths, springSources) {
            input.append(RigWire.index(path.count))
            input.append(contentsOf: path.map(RigWire.index))
            input.append(spring: spec.springs[source])
        }
        var output: [UInt32] = []
        if let object {
            if !Loom3DBridge.fill(object, RigWire.Operation.rebind.rawValue, input, into: &output) {
                self.object = nil
            }
        } else {
            object = Loom3DBridge.make(RigWire.Operation.make.rawValue, input)
        }
        guard let object, readBindings(object) else {
            self.object = nil
            legs = []
            active = false
            return
        }
        pelvisOffset = 0
        springClock = 0
        let poseWords = RigWire.poseHeader + RigSpec.maxFeet * RigWire.legWords + joints.count * 7
        poseOutput = [UInt32](repeating: 0, count: poseWords + chains.reduce(0) { $0 + 4 + $1.axes.count * 6 })
        poseInput.reserveCapacity(38 + joints.count * 10)
        boundAsset = id
    }

    private func readBindings(_ object: LoomBridgeObject) -> Bool {
        var output = [UInt32](repeating: 0, count: 1 + RigSpec.maxChains * RigWire.bindingWords)
        guard Loom3DBridge.fill(object, RigWire.Operation.bindings.rawValue, [], into: &output) else { return false }
        for index in 0 ..< Int(output[0]) {
            let start = 1 + index * RigWire.bindingWords
            let source = springSources[Int(output[start])]
            let count = Int(output[start + 1])
            var chain = Chain(joints: [], axes: [], lengths: [], spec: spec.springs[source], source: source)
            for link in 0 ..< count {
                let offset = start + 3 + link * 5
                chain.joints.append(Int(output[offset]))
                chain.axes.append(RigWire.vector(output, offset + 1))
                chain.lengths.append(RigWire.float(output, offset + 4))
            }
            chain.joints.append(Int(output[start + 2]))
            chains.append(chain)
        }
        return true
    }

    func step(node: RigNode3D, player: AnimationPlayer3D, dt: Float, docClip: String?) {
        bind(player.asset)
        instance = node.instance
        if let object {
            pendingDt += dt
            stepLocomotion(object, node: node, player: player, dt: dt, docClip: docClip)
        }
        player.markPoseDirty()
        player.evaluatePose()
    }

    func releaseLocomotion(speed: Float?, player: AnimationPlayer3D) {
        guard let object else { return }
        var output = [UInt32](repeating: 0, count: 3)
        if Loom3DBridge.fill(object, RigWire.Operation.release.rawValue, [RigWire.optional(speed)], into: &output) {
            updatePlayback(output, player: player)
        }
    }

    private func stepLocomotion(_ object: LoomBridgeObject, node: RigNode3D, player: AnimationPlayer3D, dt: Float, docClip: String?) {
        let loco = spec.locomotion
        let managed = docClip == nil || docClip == loco?.walk || docClip == loco?.run || docClip == loco?.idle
        var input = [RigWire.flag(loco != nil)]
        input.append(loco?.speeds.x ?? 0)
        input.append(loco?.speeds.y ?? 0)
        input.append(loco?.lean ?? 0)
        input.append(RigWire.flag(loco?.face ?? false))
        input.append(loco?.turn ?? 0)
        input.append(vector: node.position)
        input.append(matrix: instance)
        input.append(dt)
        input.append(RigWire.flag(managed))
        input.append(RigWire.optional(node.speed))
        input.append(RigWire.optional(walkClip >= 0 ? player.asset.clips[walkClip].duration : nil))
        input.append(RigWire.optional(runClip >= 0 ? player.asset.clips[runClip].duration : nil))
        input.append(RigWire.flag(idleClip >= 0))
        guard Loom3DBridge.fill(object, RigWire.Operation.locomotion.rawValue, input, into: &locomotionOutput) else { return }
        velocity = RigWire.vector(locomotionOutput, 3)
        speed = RigWire.float(locomotionOutput, 6)
        moving = locomotionOutput[7] != 0
        heading = RigWire.float(locomotionOutput, 8)
        yawOffset = RigWire.float(locomotionOutput, 9)
        leanRoll = RigWire.float(locomotionOutput, 10)
        leanPitch = RigWire.float(locomotionOutput, 11)
        updatePlayback(locomotionOutput, player: player)
    }

    private func updatePlayback(_ output: [UInt32], player: AnimationPlayer3D) {
        switch output[0] {
        case 1:
            player.setLocomotionBlend(clip: -1, weight: 0)
        case 2:
            player.setLocomotionBlend(clip: -1, weight: 0)
            if output[2] != 0, player.clipIndex != idleClip, let idle = spec.locomotion?.idle {
                player.play(clip: idle, loop: true, blend: spec.locomotion?.blend ?? 0)
            }
        case 3:
            if player.clipIndex != walkClip || !player.playing, let loco = spec.locomotion {
                player.play(clip: loco.walk, loop: true, blend: loco.blend)
            }
            player.setLocomotionBlend(clip: runClip, weight: RigWire.float(output, 2))
        default:
            return
        }
        player.setSpeed(RigWire.float(output, 1))
    }

    func apply(to player: AnimationPlayer3D) {
        guard player.asset.skeleton != nil, boundAsset == ObjectIdentifier(player.asset) else { return }
        let dt = pendingDt
        pendingDt = 0
        guard let object else { return }
        preparePose(player, dt: dt)
        let finished: Bool
        if let probe, !legs.isEmpty, (spec.footIK?.weight ?? 0) > 0 {
            guard Loom3DBridge.fill(object, RigWire.Operation.prepare.rawValue, poseInput, into: &queryOutput) else { return }
            hitInput.removeAll(keepingCapacity: true)
            for query in 0 ..< Int(queryOutput[0]) {
                let offset = 1 + query * 4
                let hit = probe(RigWire.float(queryOutput, offset), RigWire.float(queryOutput, offset + 1),
                                RigWire.float(queryOutput, offset + 2), RigWire.float(queryOutput, offset + 3))
                hitInput.append(RigWire.flag(hit != nil))
                hitInput.append(hit?.height ?? 0)
                hitInput.append(vector: hit?.normal ?? .zero)
            }
            finished = Loom3DBridge.fill(object, RigWire.Operation.finish.rawValue, hitInput, into: &poseOutput)
        } else {
            finished = Loom3DBridge.fill(object, RigWire.Operation.apply.rawValue, poseInput, into: &poseOutput)
        }
        if finished { readPose(player, dt: dt) }
    }

    private func preparePose(_ player: AnimationPlayer3D, dt: Float) {
        let ik = spec.footIK
        let look = spec.lookAt
        poseInput.removeAll(keepingCapacity: true)
        poseInput.append(matrix: instance)
        poseInput.append(dt)
        poseInput.append(time)
        poseInput.append(vector: sceneWind)
        poseInput.append(RigWire.flag(lookTarget != nil))
        poseInput.append(vector: lookTarget ?? .zero)
        poseInput.append(RigWire.flag(ik != nil))
        poseInput.append(ik?.weight ?? 0)
        poseInput.append(ik?.maxStep ?? 0)
        poseInput.append(RigWire.flag(ik?.align ?? false))
        poseInput.append(RigWire.flag(ik?.events == true || ik?.dust != nil))
        poseInput.append(ik?.tilt ?? 0)
        poseInput.append(RigWire.flag(look != nil))
        poseInput.append(look?.weight ?? 0)
        poseInput.append(look?.smoothing ?? 0)
        poseInput.append(look?.limits.x ?? 0)
        poseInput.append(look?.limits.y ?? 0)
        for joint in player.localT.indices {
            poseInput.append(translation: player.localT[joint], rotation: player.localR[joint], scale: player.localS[joint])
        }
    }

    private func readPose(_ player: AnimationPlayer3D, dt: Float) {
        active = poseOutput[0] != 0
        pelvisOffset = RigWire.float(poseOutput, 1)
        lookYaw = RigWire.float(poseOutput, 2)
        lookPitch = RigWire.float(poseOutput, 3)
        lookWeight = RigWire.float(poseOutput, 4)
        springClock = RigWire.float(poseOutput, 5)
        for i in legs.indices {
            let offset = RigWire.poseHeader + i * RigWire.legWords
            legs[i].offset = RigWire.float(poseOutput, offset)
            legs[i].normal = RigWire.vector(poseOutput, offset + 1)
            legs[i].ankle = RigWire.float(poseOutput, offset + 4)
            legs[i].contact = poseOutput[offset + 5] != 0
            legs[i].settled = poseOutput[offset + 6] != 0
            if moving, dt > 0, poseOutput[offset + 7] != RigWire.missing, let ik = spec.footIK {
                if ik.events, player.pendingEvents.count < 16 { player.pendingEvents.append(("footstep", legs[i].name)) }
                if ik.dust != nil, footsteps.count < 8 { footsteps.append(RigWire.vector(poseOutput, offset + 7)) }
            }
        }
        var offset = RigWire.poseHeader + RigSpec.maxFeet * RigWire.legWords
        for i in player.localT.indices {
            player.localT[i] = RigWire.vector(poseOutput, offset)
            player.localR[i] = RigWire.quaternion(poseOutput, offset + 3)
            offset += 7
        }
        player.composeGlobals()
        for i in chains.indices {
            chains[i].rootWorld = RigWire.vector(poseOutput, offset)
            let count = Int(poseOutput[offset + 3])
            chains[i].tails.removeAll(keepingCapacity: true)
            chains[i].previous.removeAll(keepingCapacity: true)
            for link in 0 ..< count {
                let start = offset + 4 + link * 6
                chains[i].tails.append(RigWire.vector(poseOutput, start))
                chains[i].previous.append(RigWire.vector(poseOutput, start + 3))
            }
            offset += 4 + chains[i].axes.count * 6
        }
    }
}

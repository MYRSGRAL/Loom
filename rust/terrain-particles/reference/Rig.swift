import Foundation
@testable import Loom3D
import LoomModelPayload
import LoomSIMD

private let rigParents: [Int32] = [5, 11, 10, -1, 3, 6, 4, 4, 4, 0, 8, 7, 4, 12, 13, 0, 15, -1]
private let rigOffsets: [F3] = [
    F3(0, 0.1875, 0), F3(0, -0.5, 0.125), F3(0, -0.5, 0.125),
    .zero, F3(0, 1.125, 0), F3(0, 0.25, 0), F3(0, 0.25, 0),
    F3(-0.25, 0, 0), F3(0.25, 0, 0), F3(0.125, 0.0625, 0.125),
    F3(0, -0.5, -0.125), F3(0, -0.5, -0.125), F3(0, 0, -0.25),
    F3(0, -0.125, -0.25), F3(0, -0.125, -0.25), F3(0.125, 0.1875, 0),
    F3(0, 0.125, 0), F3(-0.5, 0.25, 0.5),
]
private let rigSteps: [Float] = [1.0 / 60, 1.0 / 60, 0, 1.0 / 240, 1.0 / 30, 0.2, 1.0 / 144, 0.7, 1.0 / 60, 1.0 / 60, 1.0 / 60]

private func rigCentered(_ rng: inout CompareRNG) -> Float { rng.unitFloat() * 2 - 1 }
private func rigFloats(_ v: F3) -> [Float] { [v.x, v.y, v.z] }
private func rigFloats(_ v: F4) -> [Float] { [v.x, v.y, v.z, v.w] }
private func rigFloats(_ m: M4) -> [Float] { (0..<4).flatMap { rigFloats(m[$0]) } }

private func writeRigMath(_ writer: inout CompareWriter, _ rng: inout CompareRNG) throws {
    let vectors: [(F3, F3)] = [
        (.zero, .zero), (F3(1, 0, 0), F3(-1, 0, 0)),
        (F3(0, 1, 0), F3(0, -1, 0)), (F3(0, 1, 0), F3(1, 0, 0)),
        (F3(0, 1, 0), F3(2e-7, 2, 0)), (F3(1e-10, 0, 0), F3(0, 1, 0)),
    ]
    for (i, (a, b)) in vectors.enumerated() {
        try writer.floats("math.\(i).from-to", rigFloats(RigMath.fromTo(a, b).vector))
    }
    for i in 0..<32 {
        let a = F3(rigCentered(&rng), rigCentered(&rng), rigCentered(&rng))
        let b = F3(rigCentered(&rng), rigCentered(&rng), rigCentered(&rng))
        let q = RigMath.fromTo(a, b)
        try writer.floats("random-math.\(i).from-to", rigFloats(q.vector))
        try writer.floats("random-math.\(i).limited", rigFloats(RigMath.limited(q, maxAngle: rng.unitFloat()).vector))
    }
    let q = simd_quatf(angle: 2, axis: F3(0, 0, 1))
    let maxima: [Float] = [0, 1e-7, 0.6, 2, 4]
    for (i, max) in maxima.enumerated() {
        try writer.floats("angle-limit.\(i)", rigFloats(RigMath.limited(q, maxAngle: max).vector))
    }
}

private struct RigStateFieldError: Error {
    var name: String
}

private func rigStateFloat(_ object: Any, _ name: String) throws -> Float {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == name })?.value as? Float else {
        throw RigStateFieldError(name: name)
    }
    return value
}

private func writeRigFrames(_ writer: inout CompareWriter, _ rng: inout CompareRNG, _ scenario: String) throws {
    let random = scenario == "random-pose"
    let degenerate = scenario == "degenerate-pose"
    let singular = scenario == "singular-modifiers"
    let bind = rigOffsets.enumerated().map { j, v in degenerate && (j == 1 || j == 14) ? F3.zero : v }
    let joints = zip(rigParents, bind).enumerated().map { j, pair in
        ModelPreviewPayload.Joint(name: "j\(j)", parentIndex: pair.0, bindTranslation: pair.1)
    }
    let mesh = ModelPreviewPayload.Mesh(positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], normals: [], texcoords: [], indices: [0, 1, 2], material: -1)
    let clips: [ModelPreviewPayload.AnimationClip] = [
        .init(name: "walk", duration: 1, tracks: []),
        .init(name: "run", duration: 0.75, tracks: []),
        .init(name: "idle", duration: 1, tracks: []),
    ]
    let asset = try Model3DAsset(id: "rig-\(scenario)", payload: .init(
        meshes: [mesh], materials: [], textures: [], skeleton: .init(joints: joints), animations: clips
    ))
    let player = AnimationPlayer3D(asset: asset)
    var spec = RigSpec(
        footIK: RigFootIK(feet: ["j1", "j2"], weight: 0.75, tilt: 12, dust: scenario == "ordinary-pose" ? 0xFFFF_FFFF : nil),
        lookAt: RigLookAt(joints: ["j0", "j5"], eyes: ["j9"], limits: SIMD2(25, 12)),
        springs: [
            RigSpring(joints: ["j12", "j13", "j14"], sceneWind: true),
            RigSpring(joints: ["j0", "j15", "j16"], wind: F3(-0.25, 0, 0.125)),
        ],
        locomotion: RigLocomotion(walk: "walk", run: degenerate ? nil : "run", idle: degenerate ? nil : "idle", leanJoint: "j6", face: !degenerate)
    )
    let rig = CharacterRig3D(spec: spec)
    var x: Float = 0, z: Float = 0, time: Float = 0
    for (i, dt) in rigSteps.enumerated() {
        let name = "\(scenario).\(i)"
        let direction: Float = i < 7 ? 1 : -1
        let vx: Float = random ? 1.5 + rng.unitFloat() : 2.375
        let vz: Float = random ? rigCentered(&rng) : 0.75
        x += direction * vx * dt
        z += vz * dt
        if i == 6 { x += 8 }
        time += dt
        let position = F3(x, 0, z)
        let q = simd_quatf(angle: i >= 8 ? -3 : x * 0.375, axis: F3(0, 1, 0))
        let scale = random ? F3(1.125, 0.875, 1.25) : (singular ? F3(0, 1, 1) : F3(repeating: 1))
        let instance = M3D.tqs(position, q, scale)
        rig.time = time
        rig.sceneWind = F3(0.125, 0, 0.25)
        switch i {
        case 2, 6: rig.lookTarget = nil
        case 4: rig.lookTarget = F3(1.5, 2.25, -5)
        default: rig.lookTarget = F3(1.5, 2.25, 3)
        }
        spec.lookAt?.limits = i == 9 ? .zero : SIMD2(25, 12)
        spec.lookAt?.smoothing = i == 9 ? 0 : 0.15
        spec.springs[1].damping = i >= 8 ? 0.625 : 0.2
        rig.update(spec: spec)
        player.advance(dt: dt)
        rig.step(node: RigNode3D(instance: instance, position: position, speed: 0.75), player: player, dt: dt, docClip: i == 4 || i == 5 ? "external" : nil)
        var translations = bind
        var rotations = [F4](repeating: RigMath.identity.vector, count: bind.count)
        var scales = [F3](repeating: F3(repeating: 1), count: bind.count)
        for j in bind.indices {
            if random {
                translations[j].x += rigCentered(&rng) * 0.03125
                rotations[j] = simd_quatf(angle: rigCentered(&rng) * 0.7, axis: F3(0, 1, 0)).vector
                scales[j].x += rigCentered(&rng) * 0.125
            } else if j == 4 && (3...5).contains(i) {
                translations[j].y += 0.375
            } else if j == 6 {
                rotations[j] = simd_quatf(angle: Float(i) * 0.03125, axis: F3(1, 0, 0)).vector
            }
        }
        player.localT = translations
        player.localR = rotations
        player.localS = scales
        player.composeGlobals()
        var queries: [Float] = []
        rig.probe = { x, z, top, bottom in
            queries += [x, z, top, bottom]
            if singular { return CharacterRig3D.GroundHit(height: 0, normal: F3(0.25, 1, -0.5)) }
            guard i != 2 else { return nil }
            let level: Float = i % 3 == 0 ? 0.1875 : -0.0625
            let normal = degenerate ? .zero : (i == 5 ? F3(-0.25, -1, 0.5) : F3(0.25, 1, -0.5))
            return CharacterRig3D.GroundHit(height: level + x * 0.125 - z * 0.0625, normal: normal)
        }
        rig.apply(to: player)
        try writer.floats("\(name).input.instance", rigFloats(instance))
        try writer.floats("\(name).input.translation", translations.flatMap(rigFloats))
        try writer.floats("\(name).input.rotation", rotations.flatMap(rigFloats))
        try writer.floats("\(name).input.scale", scales.flatMap(rigFloats))
        try writer.words("\(name).flags", [UInt32(truncatingIfNeeded: player.clipIndex), player.playing ? 1 : 0, rig.active ? 1 : 0, rig.moving ? 1 : 0])
        try writer.floats("\(name).locomotion", [player.speed, rigStateFloat(player, "locomotionWeight"), rig.speed, rig.heading,
                                               rig.yawOffset, rigStateFloat(rig, "leanRoll"), rigStateFloat(rig, "leanPitch")])
        try writer.floats("\(name).velocity", rigFloats(rig.velocity))
        try writer.floats("\(name).queries", queries)
        try writer.floats("\(name).state", ["pelvisOffset", "lookYaw", "lookPitch", "lookWeight", "springClock"].map { try rigStateFloat(rig, $0) })
        for (j, leg) in rig.legs.enumerated() {
            try writer.word("\(name).foot.\(j).contact", leg.contact ? 1 : 0)
            try writer.floats("\(name).foot.\(j).plane", [leg.offset] + rigFloats(leg.normal))
        }
        if scenario == "ordinary-pose" {
            let events = player.pendingEvents.filter { $0.name == "footstep" }
            guard events.count == rig.footsteps.count, i != 6 || !rig.footsteps.isEmpty else {
                throw RigStateFieldError(name: "\(name).footsteps")
            }
            try writer.floats("\(name).footsteps", rig.footsteps.flatMap(rigFloats))
            rig.footsteps.removeAll(keepingCapacity: true)
            player.pendingEvents.removeAll(keepingCapacity: true)
        }
        for (j, chain) in rig.chains.enumerated() {
            try writer.floats("\(name).spring.\(j).root", rigFloats(chain.rootWorld))
            try writer.floats("\(name).spring.\(j).tail", chain.tails.flatMap(rigFloats))
            try writer.floats("\(name).spring.\(j).previous", chain.previous.flatMap(rigFloats))
        }
        try writer.floats("\(name).local.translation", player.localT.flatMap(rigFloats))
        try writer.floats("\(name).local.rotation", player.localR.flatMap(rigFloats))
        try writer.floats("\(name).local.scale", player.localS.flatMap(rigFloats))
        try writer.floats("\(name).global", player.globalPose.flatMap(rigFloats))
    }
}

private func writeRigSingularInstance(_ writer: inout CompareWriter) throws {
    let mesh = ModelPreviewPayload.Mesh(positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], normals: [], texcoords: [], indices: [0, 1, 2], material: -1)
    let asset = try Model3DAsset(id: "rig-singular-instance", payload: .init(
        meshes: [mesh], materials: [], textures: [], skeleton: .init(joints: [.init(name: "root", parentIndex: -1)])
    ))
    let player = AnimationPlayer3D(asset: asset)
    let target = F3(2, 0, 3)
    let rig = CharacterRig3D(spec: RigSpec(
        lookAt: RigLookAt(point: target, joints: ["missing"], eyes: ["root"]),
        locomotion: RigLocomotion(walk: "walk", leanJoint: "root", face: true)
    ))
    rig.lookTarget = target
    let positions: [Float] = [0, 0.0625, 0.125]
    for (i, x) in positions.enumerated() {
        let position = F3(x, 0, 0)
        let instance = M3D.tqs(position, RigMath.identity, F3(0, 1, 1))
        rig.step(node: RigNode3D(instance: instance, position: position), player: player, dt: 1.0 / 60, docClip: nil)
        player.localT[0] = F3(1 + x, 2, 3)
        player.composeGlobals()
        rig.apply(to: player)
        let name = "singular-instance.\(i)"
        try writer.floats("\(name).global", rigFloats(player.globalPose[0]))
        try writer.floats("\(name).locomotion", [rig.yawOffset, rig.speed])
        try writer.word("\(name).active", rig.active ? 1 : 0)
    }
}

func writeRig(_ writer: inout CompareWriter, _ rng: inout CompareRNG) throws {
    try writeRigMath(&writer, &rng)
    for scenario in ["ordinary-pose", "random-pose", "degenerate-pose", "singular-modifiers"] {
        try writeRigFrames(&writer, &rng, scenario)
    }
    try writeRigSingularInstance(&writer)
}

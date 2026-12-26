import CLoomBridge

public enum Loom3DBridge {
    public static func fill(_ op: UInt32, _ input: [UInt32], _ samples: [Float] = [],
                            into output: inout [UInt32], count: Int? = nil) -> Bool {
        let length = count ?? output.count
        guard length >= 0, length <= output.count else { return false }
        return loom_3d_fill(op, input, input.count, samples, samples.count, &output, length) == LOOM_BRIDGE_DONE
    }

    public static func fillFloats(_ op: UInt32, _ input: [UInt32], into output: inout [Float]) -> Bool {
        loom_3d_heights(op, input, input.count, &output, output.count) == LOOM_BRIDGE_DONE
    }

    public static func words(_ op: UInt32, _ input: [UInt32], _ samples: [Float] = [], original: [Float] = []) -> [UInt32]? {
        read(loom_3d_words(op, input, input.count, samples, samples.count, original, original.count))
    }

    public static func voxelModel(_ input: [UInt32], bytes: [UInt8]) -> [UInt32]? {
        read(loom_3d_voxels(input, input.count, bytes, bytes.count))
    }

    private static func read(_ answer: LoomBridgeAnswer) -> [UInt32]? {
        try? answer.numbers()
    }

    public static func make(_ op: UInt32, _ input: [UInt32]) -> LoomBridgeObject? {
        try? LoomBridgeObject(loom_3d_make(op, input, input.count))
    }

    public static func fill(_ object: LoomBridgeObject, _ op: UInt32, _ input: [UInt32], into output: inout [UInt32]) -> Bool {
        withExtendedLifetime(object) {
            loom_3d_object_fill(object.id, op, input, input.count, &output, output.count) == LOOM_BRIDGE_DONE
        }
    }

    public static func rules(_ op: UInt32, _ input: [Double], into output: inout [Double]) -> Bool {
        loom_particle_rules(op, input, input.count, &output, output.count) == LOOM_BRIDGE_DONE
    }
}

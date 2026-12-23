struct GlyphGrassGrid3D {
    struct Axis {
        let count: Int
        let length: Float
        let step: Float?

        func position(_ index: Int, jitter: Float) -> Float {
            let cell = Float(index) + jitter
            let distance = step.map { cell * $0 } ?? (cell / Float(count)) * length
            return distance - length / 2
        }
    }

    let x: Axis
    let z: Axis

    init?(width: Float, depth: Float, density: Float, budget: Int) {
        guard budget > 0, density > 0 else { return nil }
        var step = 1 / density.squareRoot()
        if Double(width / step) * Double(depth / step) > Double(budget) * 4 {
            step = (width * depth / (Float(budget) * 4)).squareRoot()
        }
        if width < step || depth < step {
            let count = min(budget, Int(width * depth * density))
            guard count > 0 else { return nil }
            x = Axis(count: width < depth ? 1 : count, length: width, step: nil)
            z = Axis(count: width < depth ? count : 1, length: depth, step: nil)
        } else {
            x = Axis(count: Int(width / step), length: width, step: step)
            z = Axis(count: Int(depth / step), length: depth, step: step)
        }
    }
}

import CLoomBridge
import Foundation
import LoomBridge

public enum LoomParticles {
    public static let mostKeyframes = 64
    public static let minimumBurstDuration = 0.02
    private static let shortestLife = 0.01

    fileprivate enum Rule: UInt32 {
        case duration = 0, burst = 1, clampCells = 2, scaleDouble = 3, scaleFloat = 4, applyScale = 5
        case even = 6, normalize = 7, keyframes = 8, fade = 9, boundLife = 10
    }

    fileprivate static func numbers(_ rule: Rule, _ input: [Double], count: Int) -> [Double]? {
        guard count >= 0 else { return nil }
        var output = [Double](repeating: 0, count: count)
        guard Loom3DBridge.rules(rule.rawValue, input, into: &output) else { return nil }
        return output
    }

    public enum Shape: Equatable {
        case point, line, rectangle, circle, rectangles

        public init(named name: String?) {
            switch name {
            case "line": self = .line
            case "rectangle", "cuboid": self = .rectangle
            case "circle", "sphere": self = .circle
            case "rectangles": self = .rectangles
            default: self = .point
            }
        }
    }

    public static func field(_ value: Value, _ name: String) -> Value? {
        guard case let .record(fields) = value else { return nil }
        return fields[name]
    }

    fileprivate static func number(_ value: Value, _ name: String) -> Double? { field(value, name)?.asCoordinate.map { Double($0) } }

    public static func usesSpriteKit(_ e: Element) -> Bool {
        e.kind == .particles && (e.style.image.hasSuffix(".sks") || field(e.style.particles, "engine")?.text == "spritekit")
    }

    public static func isPlaying(_ value: Value) -> Bool { field(value, "playing")?.isTruthy ?? true }

    public static func isAdditive(_ value: Value) -> Bool { field(value, "renderMode")?.text == "additive" }

    public static func duration(_ value: Value) -> Double? {
        guard let asked = field(value, "duration")?.asDouble else { return nil }
        guard let result = numbers(.duration, [asked], count: 1)?.first else { return nil }
        return result > 0 ? result : nil
    }

    public static func burstDuration(_ value: Value, maxDuration: Double) -> Double? {
        guard let asked = field(value, "duration")?.asDouble else { return nil }
        guard let result = numbers(.burst, [asked, maxDuration], count: 1)?.first else { return nil }
        return result > 0 ? result : nil
    }

    public static func seed(of id: String) -> UInt64 {
        let bytes = Array(id.utf8)
        return loom_particle_seed(bytes, bytes.count)
    }

    public struct Area: Equatable {
        public let center: CGPoint
        public let size: CGSize

        package init(center: CGPoint, size: CGSize) {
            self.center = center
            self.size = size
        }

        public func circle(angle: CGFloat, fraction: CGFloat) -> CGPoint {
            let point = loom_particle_circle(Double(center.x), Double(center.y), Double(size.width), Double(angle), Double(fraction))
            return CGPoint(x: point.x, y: point.y)
        }
    }

    public static func area(_ value: Value, in size: CGSize) -> Area {
        func part(_ name: String) -> Double { number(value, name) ?? .nan }
        let area = loom_particle_area(Double(size.width), Double(size.height), part("x"), part("y"), part("width"), part("height"))
        return Area(center: CGPoint(x: area.x, y: area.y), size: CGSize(width: area.width, height: area.height))
    }

    public static func unplaced(_ value: Value) -> Value {
        guard case var .record(fields) = value else { return value }
        for placement in ["playing", "x", "y", "width", "height"] { fields[placement] = nil }
        return .record(fields)
    }

    public static func cells(_ value: Value) -> [Value] {
        guard case let .list(cells)? = field(value, "cells"), !cells.isEmpty else { return [value] }
        return cells
    }

    private static func singlePrecision<T: BinaryFloatingPoint>(_ type: T.Type) -> Bool? {
        if type == Double.self { return false }
        if type == Float.self { return true }
        if type == CGFloat.self { return CGFloat.significandBitCount == Float.significandBitCount }
        return nil
    }

    public static func rateScale<T: BinaryFloatingPoint>(live: T, limit: T) -> T {
        guard let float = singlePrecision(T.self) else { return live > limit ? limit / live : 1 }
        return T(loom_particle_rate_scale(Double(live), Double(limit), float))
    }

    private static func rateInputs(_ cells: [LoomParticleCell], limit: Double, span: (LoomParticleCell) -> Double) -> [Double] {
        var input = [limit]
        input.reserveCapacity(1 + cells.count * 2)
        for cell in cells {
            input.append(cell.birthRate)
            input.append(span(cell))
        }
        return input
    }

    public static func rateScale<T: BinaryFloatingPoint>(_ cells: [LoomParticleCell], limit: T, span: (LoomParticleCell) -> Double) -> T {
        guard let float = singlePrecision(T.self) else {
            return rateScale(live: cells.reduce(T.zero) { $0 + T($1.birthRate) * max(T(span($1)), T(shortestLife)) }, limit: limit)
        }
        let rates = rateInputs(cells, limit: Double(limit), span: span)
        return T(numbers(float ? .scaleFloat : .scaleDouble, rates, count: 1)?.first ?? 0)
    }

    public static func configuredCells(_ value: Value, image: String, maxDuration: Double, maxParticles: Double, cellLimit: Int? = nil, maxLife: Double? = nil, burst: Double?, span: (LoomParticleCell) -> Double) -> [LoomParticleCell] {
        let raw = cells(value), items = raw.prefix(cellLimit ?? raw.count)
        guard !items.isEmpty else { return [] }
        var list = items.map { LoomParticleCell($0, defaults: value, image: image) }
        var input = [maxDuration, maxLife == nil ? 0 : 1, maxLife ?? 0]
        input.reserveCapacity(3 + list.count * 3)
        for cell in list {
            input.append(cell.birthRate)
            input.append(cell.lifetime)
            input.append(cell.lifetimeRange)
        }
        guard let clamped = numbers(.clampCells, input, count: list.count * 3) else { return [] }
        for i in list.indices {
            list[i].birthRate = clamped[i * 3]
            list[i].lifetime = clamped[i * 3 + 1]
            list[i].lifetimeRange = clamped[i * 3 + 2]
        }
        let rates = rateInputs(list, limit: maxParticles) { burst ?? span($0) }
        guard let scaled = numbers(.applyScale, rates, count: list.count) else { return [] }
        for i in list.indices { list[i].birthRate = scaled[i] }
        return list
    }

    public static func evenTimes(count: Int) -> [Double] { numbers(.even, [], count: count) ?? [] }

    public static func normalizedTimes(_ given: [Double]) -> [Double] { numbers(.normalize, given, count: given.count) ?? [] }

    public static func sampleSegment<T: BinaryFloatingPoint>(count: Int, at progress: T, time: (Int) -> T) -> (from: Int, to: Int, fraction: T)? {
        guard count > 0 else { return nil }
        if progress <= time(0) { return (0, 0, 0) }
        for i in 1 ..< count {
            let end = time(i)
            if progress <= end {
                let start = time(i - 1)
                if let float = singlePrecision(T.self) {
                    return (i - 1, i, T(loom_particle_fraction(Double(start), Double(end), Double(progress), float)))
                }
                let span = end - start
                return (i - 1, i, span > 0 ? (progress - start) / span : 1)
            }
        }
        return (count - 1, count - 1, 0)
    }

    public static func keyframes(_ value: Value, color: (ColorRef?) -> (red: Double, green: Double, blue: Double, alpha: Double)) -> [LoomParticleColorKeyframe] {
        guard case let .list(items)? = field(value, "colors"), !items.isEmpty, items.count <= mostKeyframes else { return [] }
        let times: [Value]?
        if case let .list(given)? = field(value, "times"), given.count == items.count { times = given } else { times = nil }
        var input: [Double] = [times == nil ? 0 : 1]
        input.reserveCapacity(1 + items.count * 5)
        for (i, item) in items.enumerated() {
            let c = color(ColorRef(item))
            appendFrame(LoomParticleColorKeyframe(time: Double(times?[i].asCoordinate ?? 0), red: c.red, green: c.green, blue: c.blue, alpha: c.alpha), to: &input)
        }
        guard let frames = numbers(.keyframes, input, count: items.count * 5) else { return [] }
        return items.indices.map { frame(frames, at: $0 * 5) }
    }

    private static func appendFrame(_ frame: LoomParticleColorKeyframe, to values: inout [Double]) {
        values.append(frame.time)
        values.append(frame.red)
        values.append(frame.green)
        values.append(frame.blue)
        values.append(frame.alpha)
    }

    private static func frame(_ values: [Double], at i: Int) -> LoomParticleColorKeyframe {
        LoomParticleColorKeyframe(time: values[i], red: values[i + 1], green: values[i + 2], blue: values[i + 3], alpha: values[i + 4])
    }

    package static func fade(_ frames: [LoomParticleColorKeyframe], lifetime: Double) -> (start: LoomParticleColorKeyframe, speed: LoomParticleColorKeyframe?)? {
        guard !frames.isEmpty else { return nil }
        var input = [lifetime]
        input.reserveCapacity(1 + frames.count * 5)
        for frame in frames { appendFrame(frame, to: &input) }
        guard let result = numbers(.fade, input, count: 10) else { return nil }
        return (frame(result, at: 0), result[5] > 0 ? frame(result, at: 5) : nil)
    }
}

public struct LoomParticleColorKeyframe: Equatable {
    public var time: Double
    public var red: Double
    public var green: Double
    public var blue: Double
    public var alpha: Double
}

public struct LoomParticleCell: Equatable {
    public var birthRate: Double
    public var lifetime: Double
    public var lifetimeRange: Double
    public let velocity: Double
    public let velocityRange: Double
    public let direction: Double
    public let emissionRange: Double
    public let spin: Double
    public let spinRange: Double
    public let scale: Double
    public let scaleRange: Double
    public let scaleSpeed: Double
    public let alphaSpeed: Double
    public let alphaRange: Double
    public let colorRange: Double
    public let xAcceleration: Double
    public let yAcceleration: Double
    public let size: Double
    public let image: String

    public init(_ value: Value, defaults: Value = .null, image: String) {
        func number(_ name: String, _ fallback: Double) -> Double { LoomParticles.number(value, name) ?? LoomParticles.number(defaults, name) ?? fallback }
        func radians(_ name: String, _ fallback: Double) -> Double { loom_particle_radians(number(name, fallback)) }
        birthRate = number("birthRate", 10)
        lifetime = number("lifetime", 2)
        lifetimeRange = number("lifetimeRange", 0)
        velocity = number("velocity", 40)
        velocityRange = number("velocityRange", 0)
        direction = radians("direction", -90)
        emissionRange = radians("emissionRange", 0)
        spin = radians("spin", 0)
        spinRange = radians("spinRange", 0)
        scale = number("scale", 1)
        scaleRange = number("scaleRange", 0)
        scaleSpeed = number("scaleSpeed", 0)
        alphaSpeed = number("alphaSpeed", 0)
        alphaRange = number("alphaRange", 0)
        colorRange = number("colorRange", 0)
        xAcceleration = number("xAcceleration", 0)
        yAcceleration = number("yAcceleration", 0)
        size = number("size", 8)
        self.image = (LoomParticles.field(value, "image") ?? LoomParticles.field(defaults, "image"))?.text ?? image
    }

    public static func color(_ value: Value, defaults: Value = .null) -> ColorRef? {
        (LoomParticles.field(value, "color") ?? LoomParticles.field(defaults, "color")).flatMap { ColorRef($0) }
    }

    package mutating func boundLife(to longest: Double) {
        guard let bounded = LoomParticles.numbers(.boundLife, [lifetime, lifetimeRange, longest], count: 2) else { return }
        lifetime = bounded[0]
        lifetimeRange = bounded[1]
    }
}

import Foundation
@testable import LoomCore
import LoomGeometry

private struct CoreReader {
    let bytes: [UInt8]
    var at = 4

    private mutating func number<T: FixedWidthInteger>(_: T.Type) -> T {
        var value: T = 0
        for shift in 0..<MemoryLayout<T>.size { value |= T(truncatingIfNeeded: UInt64(bytes[at + shift]) << (8 * UInt64(shift))) }
        at += MemoryLayout<T>.size
        return value
    }

    mutating func value() -> Value {
        at += 1
        switch bytes[at - 1] {
        case 1: return .bool(false)
        case 2: return .bool(true)
        case 3: return .int(Int(number(Int64.self)))
        case 4: return .double(Double(bitPattern: number(UInt64.self)))
        case 5:
            let count = Int(number(UInt32.self))
            at += count
            return .string(String(decoding: bytes[at - count..<at], as: UTF8.self))
        case 6:
            let count = Int(number(UInt32.self))
            return .list((0..<count).map { _ in value() })
        case 7:
            var fields: [String: Value] = [:]
            for _ in 0..<Int(number(UInt32.self)) {
                guard case let .string(key) = value() else { fatalError("key") }
                fields[key] = value()
            }
            return .record(LoomRecord(fields))
        case 8:
            return .spans(LoomParsedSpans(LoomSpans.parse(value())))
        default: return .null
        }
    }
}

private final class Cells: TextMeasurer {
    func measureText(_ e: Element, maxWidth: CGFloat) -> CGSize {
        let text = e.style.spans.isNull ? e.style.text : LoomSpans.plainText(e.style.spans)
        let columns = max(1, min(1_000_000, Int(min(8_000_000, max(0, maxWidth)) / 8)))
        var rows = 0, longest = 0
        for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let count = line.utf16.count
            rows += max(1, (count + columns - 1) / columns)
            longest = max(longest, count)
        }
        if e.style.lineLimit > 0 { rows = min(rows, e.style.lineLimit) }
        return CGSize(width: min(columns, longest) * 8, height: rows * 16)
    }

    func imageSize(_ e: Element) -> CGSize { CGSize(width: 16, height: 16) }
}

private final class OpenPage {
    let session: LoomLayoutSession
    let viewport: CGSize
    let cells = Cells()

    init(_ data: Data, _ state: [String: Value], _ viewport: CGSize) throws {
        self.viewport = viewport
        session = LoomLayoutSession(document: try Document(data: data, limits: .bundled), state: state, measurer: cells, trust: .app, visibleRowsOnly: true)
        session.engine.scale = 1
        session.hostRules.rowKeep = 4
        update()
    }

    func update() {
        for _ in 0...4 {
            _ = session.layout(in: viewport)
            guard session.runtime.publishGeometry(feedback: .heldUntilSettled) else { return }
        }
    }

    func scrollable(_ e: Element) -> Element? {
        if e.style.hidden { return nil }
        if e.kind == .scroll, e.maxScrollOffset > 0 { return e }
        for child in e.children { if let found = scrollable(child) { return found } }
        return nil
    }
}

private func input(_ text: String) -> Value {
    if text == "true" || text == "false" { return .bool(text == "true") }
    return Int(text).map(Value.int) ?? Double(text).map(Value.double) ?? .string(text)
}

private func report(_ name: String, _ count: Int, _ run: (Int) throws -> Void) rethrows {
    var times: [UInt64] = []
    for at in 0..<count {
        let start = DispatchTime.now().uptimeNanoseconds
        try autoreleasepool { try run(at) }
        times.append(DispatchTime.now().uptimeNanoseconds - start)
    }
    times.sort()
    print("\(name)\t\(times[count / 2])\t\(times[0])")
}

func pageBench(_ arguments: [String]) throws {
    guard arguments.count == 7, let width = Double(arguments[1]), let height = Double(arguments[2]) else { fatalError("page BUNDLE WIDTH HEIGHT SLOT FIRST SECOND time|hold") }
    let folder = URL(fileURLWithPath: arguments[0])
    let data = try Data(contentsOf: folder.appendingPathComponent("page.loomb")), viewport = CGSize(width: width, height: height)
    let page: OpenPage = try autoreleasepool {
        var reader = CoreReader(bytes: [UInt8](try Data(contentsOf: folder.appendingPathComponent("core"))))
        _ = reader.value()
        guard case let .record(fields) = reader.value() else { fatalError("state") }
        let state = Dictionary(uniqueKeysWithValues: fields.map { ($0.key, $0.value) })
        if arguments[6] == "time" { try report("open", 15) { _ in _ = try OpenPage(data, state, viewport) } }
        return try OpenPage(data, state, viewport)
    }
    if arguments[6] == "hold" {
        print("ready")
        fflush(stdout)
        _ = readLine()
        withExtendedLifetime(page) {}
        return
    }
    let first = input(arguments[4]), second = input(arguments[5])
    report("change", 200) { at in
        page.session.runtime.set(arguments[3], at % 2 == 0 ? second : first)
        page.update()
    }
    if let target = page.scrollable(page.session.runtime.root) {
        let distance: CGFloat = target.scrollOffset.y > 0 ? -40 : 40
        report("scroll", 300) { _ in
            target.scrollOffset.y = max(0, min(target.maxScrollOffset, target.scrollOffset.y + distance))
            page.update()
        }
    }
    report("idle", 1000) { _ in page.update() }
    var count = 0
    func visit(_ e: Element) {
        count += 1
        e.children.forEach(visit)
    }
    visit(page.session.runtime.root)
    print("counts\t\(count)\t0")
}

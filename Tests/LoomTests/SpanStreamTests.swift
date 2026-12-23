import XCTest
import LoomCompiler
@testable import LoomCore

final class SpanStreamTests: XCTestCase {
    func testDesktopReadsTheSameRunsThroughEditsAndInterleavedLabels() throws {
        let document = try LoomCompiler.compile("""
        state answer = []
        VStack {
            Text(spans: answer).markdown(.rich)
            Text("separator")
            Text(spans: answer)
        }
        """)
        let runtime = LoomRuntime(document: document, trust: .app)
        var history = LoomSpans.StreamHistory()
        var items = (0..<100).map { Value.record(["text": .string("**\($0)** 👋 ")]) }
        for edit in [99, 97, 0, 98, 75, 96] {
            items[edit] = .record(["text": .string("[عنوان](open) é \(edit)"), "italic": .bool(true)])
            runtime.set("answer", .list(items))
            _ = runtime.flush()
            let labels = runtime.root.layoutChildren
            XCTAssertEqual(labels.count, 3)
            for label in labels {
                let expected = label.textRuns
                let actual = history.textRuns(for: label)
                XCTAssertTrue(actual.string.utf8.elementsEqual(expected.string.utf8))
                XCTAssertEqual(actual.rich.runs, expected.rich.runs)
                XCTAssertEqual(actual.cachedHash, expected.cachedHash)
            }
        }
    }

    func testHistorySkipsUnrelatedMessagesAndRestartsAfterAnEdit() throws {
        var history = LoomSpans.StreamHistory()
        var items = Array(repeating: Value.record(["text": .string("a")]), count: 80)
        XCTAssertNil(history.update(items))
        items[0] = .record(["text": .string("b")])
        XCTAssertNil(history.update(items))
        XCTAssertEqual(try XCTUnwrap(history.update(items)).runs, LoomSpans.parse(.list(items)).runs)
        items.append(.record(["text": .string("👋"), "italic": .bool(true)]))
        let updated = try XCTUnwrap(history.update(items))
        XCTAssertEqual(updated.runs, LoomSpans.parse(.list(items)).runs)
        XCTAssertEqual(updated.string, LoomSpans.parse(.list(items)).string)
        XCTAssertNil(history.update([]))
        XCTAssertNil(history.update(items))
    }

    func testRebuildsRichRunsAtTheFirstByteOrStyleChange() throws {
        func span(_ text: String, link: String = "") -> Value {
            .record(["text": .string(text), "background": .string("accent@0.15"), "link": .string(link), "strike": .bool(true)])
        }

        let prefix = (0..<80).map { span("\($0) 👩‍👩‍👧 العربية ") }
        let first = prefix + [span("e"), span("\u{301}"), span("[title](https://a.example)")]
        let extended = first + [span("extra")]
        let splitCluster = prefix + [span("e"), span("\u{308}"), span("[title](https://a.example)")]
        let directFirst = prefix + [span("e"), span("\u{301}"), span("title", link: "https://a.example")]
        let changedLink = prefix + [span("e"), span("\u{301}"), span("title", link: "https://b.example")]
        let decomposed = prefix + [span("e\u{301}"), span("!")]
        let changedBytes = prefix + [span("é"), span("!")]
        let changedFirst = [span("another segment")] + prefix.dropFirst()
        var previous: LoomSpans.Stream?
        for items in [first, extended, splitCluster, directFirst, changedLink, decomposed, changedBytes, changedFirst, first] {
            let stream = try XCTUnwrap(LoomSpans.Stream(items, previous: previous))
            for mode in ["", LoomRichMarkdown.mode] {
                let fresh = LoomSpans.parse(.list(items), markdown: mode, boldInk: nil)
                let reused = LoomSpans.applyingMarkdown(to: stream.rich, markdown: mode, boldInk: nil, linkWeight: "")
                XCTAssertTrue(reused.string.utf8.elementsEqual(fresh.string.utf8))
                XCTAssertEqual(reused.runs, fresh.runs)
                XCTAssertEqual(reused.links.map(\.range), fresh.links.map(\.range))
                XCTAssertEqual(reused.links.map(\.target), fresh.links.map(\.target))
            }
            previous = stream
        }
    }

    func testUnboundedOrNonRecordInputsUseTheRegularParser() throws {
        let span: Value = .record(["text": .string("text")])
        let items = Array(repeating: span, count: 100)
        let previous = try XCTUnwrap(LoomSpans.Stream(items, previous: nil))
        XCTAssertNil(LoomSpans.Stream([span], previous: previous))
        XCTAssertNil(LoomSpans.Stream(Array(repeating: span, count: 300), previous: previous))
        XCTAssertNil(LoomSpans.Stream(items + [.null], previous: previous))
        XCTAssertNil(LoomSpans.Stream(items + [.record(["text": .string("")])], previous: previous))
        let duplicate = LoomRecord(shape: .of(sorted: ["text", "text"]), values: [.string("ab"), .string("x")])
        XCTAssertNil(LoomSpans.Stream(Array(repeating: .record(duplicate), count: 64), previous: nil))
        XCTAssertNil(LoomSpans.Stream(items + [.record(["text": .string(String(repeating: "а", count: 20_000))])], previous: previous))
        XCTAssertNil(LoomSpans.Stream(items + [.record(["text": .string("end"), "quote": .record(["id": .string("nested")])])], previous: previous))
    }
}

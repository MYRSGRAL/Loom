@testable import LoomDesktop
import LoomCompiler
import LoomCore
import XCTest

final class CursorTests: XCTestCase {
    private let size = CGSize(width: 300, height: 100)
    private let middle = CGPoint(x: 150, y: 50)
    private let spoiler = """
        Text { Span("MMMM").spoiler() }.font(size: 40).frame(width: 300, height: 100).textAlign(.center)
        """

    private func open(_ source: String) throws -> Screen {
        let screen = try Screen(document: LoomCompiler.compile(source), title: "", size: size, state: [:])
        screen.type.rects = { _, _, _ in [CGRect(x: 100, y: -50, width: 100, height: 101)] }
        screen.frame(size, scale: 1, time: 0)
        return screen
    }

    func testSpoilerLosesHandAfterReveal() throws {
        let screen = try open("VStack { \(spoiler) }")
        XCTAssertEqual(screen.cursor(at: CGPoint(x: 50, y: 50)), 0)
        XCTAssertEqual(screen.cursor(at: middle), 1)
        screen.down(middle, button: 0, clicks: 1, modifiers: 0)
        screen.up(middle, button: 0, clicks: 1, modifiers: 0)
        screen.frame(size, scale: 1, time: 1)
        XCTAssertEqual(screen.cursor(at: middle), 0)
    }

    func testInteractiveOverlayBlocksSpoilerHand() throws {
        let screen = try open("""
        state covered = false
        ZStack {
            \(spoiler)
            Rect().frame(width: 300, height: 100).hidden(!covered).onTap { emit("cover") }
        }
        """)
        XCTAssertEqual(screen.cursor(at: middle), 1)
        screen.change(0) { $0.set("covered", .bool(true)) }
        screen.frame(size, scale: 1, time: 1)
        XCTAssertEqual(screen.cursor(at: middle), 0)
    }

    func testBusyContainerBlocksSpoilerHand() throws {
        let screen = try open("""
        state waiting = false
        VStack { \(spoiler) }.busy(waiting)
        """)
        XCTAssertEqual(screen.cursor(at: middle), 1)
        screen.change(0) { $0.set("waiting", .bool(true)) }
        screen.frame(size, scale: 1, time: 1)
        XCTAssertEqual(screen.cursor(at: middle), 0)
    }

    func testFieldCursorTakesPriorityOverSpoilerAboveIt() throws {
        let screen = try open("""
        ZStack {
            TextField("Name").frame(width: 300, height: 100)
            \(spoiler)
        }
        """)
        XCTAssertEqual(screen.cursor(at: middle), 2)
    }

    func testNamedPointerWinsOverSelectableTextWithoutFields() throws {
        let screen = try open("""
        ZStack {
            Text("Select").selectable().frame(width: 300, height: 100)
            Rect().frame(width: 300, height: 100).cursor("pointingHand")
        }
        """)
        XCTAssertEqual(screen.cursor(at: middle), 1)
    }

    func testPointerStillYieldsToAFieldWhenItAppears() throws {
        let screen = try open("""
        state editing = false
        ZStack {
            if editing { TextField("Name").frame(width: 300, height: 100) }
            Rect().frame(width: 300, height: 100).cursor("pointingHand")
        }
        """)
        XCTAssertEqual(screen.cursor(at: middle), 1)
        screen.change(0) { $0.set("editing", .bool(true)) }
        screen.frame(size, scale: 1, time: 1)
        XCTAssertEqual(screen.cursor(at: middle), 2)
    }
}

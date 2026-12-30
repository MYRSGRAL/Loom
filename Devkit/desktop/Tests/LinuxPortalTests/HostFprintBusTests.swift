import PlatformLinux
import PlatformServices
import XCTest
@testable import LinuxPortal

final class HostFprintBusTests: XCTestCase {
    private let reader = "/net/reactivated/Fprint/Device/0"
    private var sent: [UInt32] = []
    private var statuses: [String] = []
    private var fails = false
    private func send(_ id: UInt32, _ member: String, _ device: String) -> Bool {
        sent.append(id)
        return !fails
    }
    private func observe(_ bus: HostFprintBus) -> PlatformObservation {
        bus.onStatus(device: reader) { [self] in statuses.append("\($0):\($1)") }
    }
    func testFailedConnectLeavesCurrentNilAndConnectReusesExisting() throws {
        guard HostFprintBus.current == nil else { throw XCTSkip("HostFprintBus already connected") }
        XCTAssertNil(HostFprintBus.connect(open: { false }))
        XCTAssertNil(HostFprintBus.current)
        let bus = try XCTUnwrap(HostFprintBus.connect(open: { true }))
        defer { HostFprintBus.clearConnection(bus) }
        XCTAssertTrue(HostFprintBus.current === bus)
        var openCalls = 0
        XCTAssertTrue(HostFprintBus.connect(open: { openCalls += 1; return false }) === bus)
        XCTAssertEqual(openCalls, 0)
        bus.receive(4, id: 0, code: 0, text: "")
        XCTAssertTrue(HostFprintBus.current === bus)
    }
    func testDisconnectClearsConnectionStateAndAllowsReconnect() throws {
        guard HostFprintBus.current == nil else { throw XCTSkip("HostFprintBus already connected") }
        let bus = try XCTUnwrap(HostFprintBus.connect(send: send, open: { true }))
        let observation = observe(bus)
        var losses = 0, opens = 0, started: [Bool] = []
        var next: HostFprintBus?, found: String? = "initial"
        let loss = bus.onServiceLoss { [self] in
            losses += 1
            if HostFprintBus.current == nil {
                next = HostFprintBus.connect(send: send, open: { opens += 1; return true })
            }
        }
        defer {
            observation.cancel()
            loss.cancel()
            HostFprintBus.clearConnection(bus)
            if let next { HostFprintBus.clearConnection(next) }
        }
        HostFprintBus().receive(5, id: 0, code: 0, text: "")
        XCTAssertTrue(HostFprintBus.current === bus)
        bus.receive(4, id: 0, code: 0, text: "")
        XCTAssertTrue(HostFprintBus.current === bus)
        XCTAssertEqual(losses, 1)
        XCTAssertNil(next)
        bus.defaultDevice { found = $0 }
        bus.receive(1, id: sent[0], code: 0, text: reader)
        bus.startVerification(device: reader) { started.append($0) }
        bus.receive(5, id: 0, code: 0, text: "")
        bus.receive(2, id: sent[0], code: 1, text: "")
        bus.receive(2, id: sent[1], code: 1, text: "")
        bus.receive(3, id: sent[1], code: 1, text: "verify-match")
        bus.receive(5, id: 0, code: 0, text: "")
        XCTAssertNil(found)
        XCTAssertEqual(started, [false])
        XCTAssertEqual(statuses, [])
        XCTAssertEqual(losses, 2)
        XCTAssertEqual(opens, 1)
        let replacement = try XCTUnwrap(next)
        XCTAssertFalse(replacement === bus)
        let fresh = observe(replacement)
        defer { fresh.cancel() }
        bus.claim(device: reader) { XCTAssertFalse($0) }
        XCTAssertEqual(sent.count, 2)
        replacement.defaultDevice { found = $0 }
        replacement.startVerification(device: reader) { started.append($0) }
        XCTAssertEqual(Array(sent.prefix(2)), Array(sent.suffix(2)))
        HostFprintBus.route(bus.generation, 1, sent[0], 0, "old")
        HostFprintBus.route(bus.generation, 2, sent[0], 1, "")
        HostFprintBus.route(bus.generation, 2, sent[1], 1, "")
        HostFprintBus.route(bus.generation, 3, sent[1], 1, "verify-match")
        HostFprintBus.route(bus.generation, 5, 0, 0, "")
        XCTAssertTrue(HostFprintBus.current === replacement)
        XCTAssertEqual(started, [false])
        XCTAssertEqual(statuses, [])
        HostFprintBus.route(replacement.generation, 1, sent[2], 0, reader)
        HostFprintBus.route(replacement.generation, 2, sent[2], 1, "")
        HostFprintBus.route(replacement.generation, 2, sent[3], 1, "")
        HostFprintBus.route(replacement.generation, 3, sent[3], 1, "verify-match")
        XCTAssertEqual(found, reader)
        XCTAssertEqual(started, [false, true])
        XCTAssertEqual(statuses, ["verify-match:true"])
    }
}

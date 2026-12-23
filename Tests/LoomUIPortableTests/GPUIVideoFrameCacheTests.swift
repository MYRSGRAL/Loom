import XCTest
@testable import LoomUI

final class GPUIVideoFrameCacheTests: XCTestCase {
    private final class Token {}
    private final class Observation {
        weak var source: Token?
        weak var buffer: Token?
    }

    private enum Gravity { case aspect, fill }
    private typealias Cache = GPUIVideoFrameCache<Token, Int, Gravity>

    func testReusesAnIdenticalBufferForItsSourceWithoutConvertingAgain() {
        let first = Token(), second = Token(), buffer = Token()
        var cache = Cache()
        cache.beginFrame()
        XCTAssertEqual(cache.frame(of: first, displaying: (buffer, { 10 }, .aspect))?.image, 10)
        cache.drew(9, of: first)
        cache.beginFrame()
        let repeated = cache.frame(of: first, displaying: (buffer, {
            XCTFail("Повторный буфер не требует преобразования")
            return nil
        }, .fill))
        XCTAssertEqual(repeated?.image, 10)
        XCTAssertEqual(repeated?.gravity, .aspect)
        XCTAssertEqual(repeated?.drawn, 9)
        let independent = cache.frame(of: second, displaying: (buffer, { 20 }, .fill))
        XCTAssertEqual(independent?.image, 20)
        XCTAssertEqual(independent?.gravity, .fill)
        XCTAssertNil(independent?.drawn)
    }

    func testFailedConversionKeepsThePreviousFrameAndRetriesTheNewBuffer() {
        let source = Token(), old = Token(), new = Token()
        var cache = Cache()
        cache.beginFrame()
        XCTAssertNil(cache.frame(of: source, displaying: (old, { nil }, .aspect)))
        XCTAssertEqual(cache.frame(of: source, displaying: (old, { 10 }, .aspect))?.image, 10)
        cache.drew(8, of: source)
        cache.beginFrame()
        let retained = cache.frame(of: source, displaying: (new, { nil }, .fill))
        XCTAssertEqual(retained?.image, 10)
        XCTAssertEqual(retained?.gravity, .aspect)
        XCTAssertEqual(retained?.drawn, 8)
        cache.beginFrame()
        let replaced = cache.frame(of: source, displaying: (new, { 20 }, .fill))
        XCTAssertEqual(replaced?.image, 20)
        XCTAssertEqual(replaced?.gravity, .fill)
        XCTAssertEqual(replaced?.drawn, 8)
        cache.drew(20, of: source)
        cache.beginFrame()
        XCTAssertEqual(cache.frame(of: source, displaying: (new, { nil }, .fill))?.drawn, 20)
    }

    func testUnavailableAndUnvisitedSourcesExpireAtTheNextFrame() {
        let unavailable = Token(), unvisited = Token(), buffer = Token()
        var cache = Cache()
        cache.beginFrame()
        XCTAssertNotNil(cache.frame(of: unavailable, displaying: (buffer, { 10 }, .aspect)))
        XCTAssertNotNil(cache.frame(of: unvisited, displaying: (buffer, { 20 }, .fill)))
        cache.beginFrame()
        XCTAssertNil(cache.frame(of: unavailable, displaying: nil))
        cache.drew(10, of: unavailable)
        cache.beginFrame()
        XCTAssertNil(cache.frame(of: unavailable, displaying: (buffer, { nil }, .aspect)))
        XCTAssertNil(cache.frame(of: unvisited, displaying: (buffer, { nil }, .fill)))
    }

    func testKeepsTheBufferWithoutKeepingTheSourceAlive() {
        var source: Token? = Token()
        var buffer: Token? = Token()
        let kept = Observation()
        kept.source = source
        kept.buffer = buffer
        var cache = Cache()
        cache.beginFrame()
        if let source, let buffer {
            XCTAssertNotNil(cache.frame(of: source, displaying: (buffer, { 10 }, .aspect)))
        }
        source = nil
        buffer = nil
        XCTAssertNil(kept.source)
        XCTAssertNotNil(kept.buffer)
        cache.beginFrame()
        XCTAssertNotNil(kept.buffer)
        cache.beginFrame()
        XCTAssertNil(kept.buffer)
    }
}

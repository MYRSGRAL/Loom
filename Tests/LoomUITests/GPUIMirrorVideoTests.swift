#if DEBUG && os(macOS)
import AppKit
import LoomCoreAnimationCA
import XCTest
@testable import LoomUI

private final class FakeVideoLayer: CALayer {
    var shown: (buffer: NSObject, image: CGImage)?
    override func action(forKey event: String) -> CAAction? { NSNull() }
}

final class GPUIMirrorVideoTests: XCTestCase {
    private var savedNatives: [AnyClass] = []
    private var savedDisplayed = GPUIVideoFrames.displayed
    private var savedPlays = GPUIVideoFrames.plays

    override func setUp() {
        savedNatives = GPUIMirror.nativeClasses
        savedDisplayed = GPUIVideoFrames.displayed
        savedPlays = GPUIVideoFrames.plays
        GPUIVideoFrames.plays = { $0 is FakeVideoLayer }
        GPUIMirror.nativeClasses.append(FakeVideoLayer.self)
        GPUIVideoFrames.displayed = { layer in
            guard let video = layer as? FakeVideoLayer, let frame = video.shown else { return nil }
            return (frame.buffer, { frame.image }, .fill)
        }
    }

    override func tearDown() {
        GPUIMirror.nativeClasses = savedNatives
        GPUIVideoFrames.displayed = savedDisplayed
        GPUIVideoFrames.plays = savedPlays
    }

    func testDefaultProviderChecksCaptureEligibilityBeforeReadingVideo() throws {
        guard #available(macOS 14.4, *) else { throw XCTSkip("Чтение текущего видеобуфера требует macOS 14.4") }
        let layer = LoomVideoLayer()
        XCTAssertTrue(savedPlays(layer))
        layer.preventsCapture = true
        XCTAssertFalse(savedPlays(layer))
        XCTAssertNil(savedDisplayed(layer))
    }

    private func picture(_ width: Int, _ height: Int, _ red: CGFloat) throws -> CGImage {
        let context = try XCTUnwrap(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                              space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(CGColor(srgbRed: red, green: 0, blue: 1 - red, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        return try XCTUnwrap(context.makeImage())
    }

    func testPictureReplacementAlsoRefreshesPlayingVideo() throws {
        let root = CALayer()
        root.isGeometryFlipped = true
        root.frame = CGRect(x: 0, y: 0, width: 200, height: 100)
        let sticker = CALayer()
        sticker.delegate = LoomActionlessDelegate.shared
        sticker.frame = CGRect(x: 10, y: 10, width: 40, height: 40)
        sticker.contents = try picture(8, 8, 0)
        root.addSublayer(sticker)
        let video = FakeVideoLayer()
        video.frame = CGRect(x: 80, y: 10, width: 80, height: 40)
        video.shown = (NSObject(), try picture(16, 8, 0))
        root.addSublayer(video)
        let mirror = GPUIMirror()
        func render(_ time: Double) -> [GPUIResource] {
            CATransaction.flush()
            let frame = mirror.frame(root: root, size: root.bounds.size, scale: 2, time: time)
            XCTAssertTrue(frame.animates)
            XCTAssertEqual(mirror.statistics.replacedPictures, 0)
            return mirror.items.compactMap {
                guard case let .image(image) = $0 else { return nil }
                return image.resource
            }
        }

        let first = render(1)
        sticker.contents = try picture(8, 8, 1)
        video.shown = (NSObject(), try picture(16, 8, 1))
        let second = render(2)
        XCTAssertEqual(first.count, 2)
        XCTAssertEqual(second.count, 2)
        XCTAssertTrue(Set(first).isDisjoint(with: second))
    }

    func testAPlayingVideoIsDrawnInTheSceneAndMovesWithItsRow() throws {
        let root = CALayer()
        root.isGeometryFlipped = true
        root.frame = CGRect(x: 0, y: 0, width: 200, height: 200)
        let content = CALayer()
        content.delegate = LoomActionlessDelegate.shared
        content.frame = root.bounds
        root.addSublayer(content)
        let row = CALayer()
        row.delegate = LoomActionlessDelegate.shared
        row.frame = CGRect(x: 0, y: 20, width: 200, height: 60)
        content.addSublayer(row)
        let video = FakeVideoLayer()
        video.frame = CGRect(x: 10, y: 10, width: 80, height: 40)
        row.addSublayer(video)
        let mirror = GPUIMirror()
        let sink = GPUIRecordingSink()
        func record() -> [CGRect] {
            CATransaction.flush()
            return mirror.frame(root: root, size: root.bounds.size, scale: 2, time: 1, sink: sink).natives
        }

        XCTAssertEqual(record(), [CGRect(x: 10, y: 30, width: 80, height: 40)])
        XCTAssertTrue(sink.images.isEmpty)

        video.shown = (NSObject(), try picture(16, 8, 1))
        XCTAssertEqual(record(), [])
        XCTAssertEqual(sink.images.map(\.rect), [CGRect(x: 10, y: 30, width: 80, height: 40)])
        let first = try XCTUnwrap(sink.images.first?.resource)

        content.bounds.origin.y = 15
        XCTAssertEqual(record(), [])
        XCTAssertEqual(sink.images.map(\.rect), [CGRect(x: 10, y: 15, width: 80, height: 40)])
        XCTAssertEqual(sink.images.first?.resource, first)

        video.shown = (NSObject(), try picture(16, 8, 0))
        row.position.y += 7
        XCTAssertEqual(record(), [])
        XCTAssertEqual(sink.images.map(\.rect), [CGRect(x: 10, y: 22, width: 80, height: 40)])
        XCTAssertNotEqual(sink.images.first?.resource, first)

        video.shown = (NSObject(), try picture(32, 8, 1))
        XCTAssertEqual(record(), [])
        let cropped = try XCTUnwrap(sink.images.first)
        XCTAssertEqual(cropped.rect, CGRect(x: 10, y: 22, width: 80, height: 40))
        XCTAssertEqual(cropped.source.width, 0.5, accuracy: 0.001)
    }
}
#endif

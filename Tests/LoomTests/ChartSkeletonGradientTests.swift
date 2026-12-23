import LoomCore
import XCTest

final class ChartSkeletonGradientTests: XCTestCase {
    private let bounds = CGRect(x: 0, y: 0, width: 100, height: 10)

    func testStaticProfileKeepsOnlyInteriorBends() {
        let gradient = ChartSkeletonGradient(animated: false, time: 0.3)
        let stops = gradient.stops(in: bounds, width: bounds.width)
        XCTAssertEqual(stops.map(\.position), [0, 0.5, 1])
        XCTAssertEqual(stops.map(\.intensity), [0, 1, 0])
    }

    func testAnimationMovesAndRepeatsTheProfile() {
        let start = ChartSkeletonGradient(animated: true, time: 0).stops(in: bounds, width: bounds.width)
        let peak = ChartSkeletonGradient(animated: true, time: 1.35 / 2).stops(in: bounds, width: bounds.width)
        let cycle = ChartSkeletonGradient(animated: true, time: 1.35).stops(in: bounds, width: bounds.width)
        XCTAssertEqual(start.map(\.position), [0, 1])
        XCTAssertEqual(start.map(\.intensity), [0, 0])
        XCTAssertEqual(peak.map(\.position), [0, 0.5, 1])
        XCTAssertEqual(peak.map(\.intensity), [0, 1, 0])
        XCTAssertEqual(cycle.map(\.position), start.map(\.position))
        XCTAssertEqual(cycle.map(\.intensity), start.map(\.intensity))
    }

    func testOffsetBoneProjectsAllThreeBendsIntoLocalCoordinates() {
        let rect = CGRect(x: -25, y: 0, width: 150, height: 10)
        let stops = ChartSkeletonGradient(animated: false, time: 0).stops(in: rect, width: bounds.width)
        XCTAssertEqual(stops.map(\.position), [0, 1.0 / 6, 0.5, 5.0 / 6, 1])
        XCTAssertEqual(stops.map(\.intensity), [0, 0, 1, 0, 0])
    }

    func testInvalidWidthsDoNotProduceNonFiniteStops() {
        let gradient = ChartSkeletonGradient(animated: false, time: 0)
        XCTAssertTrue(gradient.stops(in: .zero, width: bounds.width).isEmpty)
        XCTAssertTrue(gradient.stops(in: bounds, width: 0).isEmpty)
    }
}

@testable import Loom3D
import XCTest

final class GlyphGrassGrid3DTests: XCTestCase {
    func testNarrowStripsKeepTheirDensityAndSpanTheLongAxis() throws {
        for (width, depth) in [(0.1, 1000), (1000, 0.1), (0.25, 16), (16, 0.25)] as [(Float, Float)] {
            for budget in [7, 20_000] {
                let grid = try XCTUnwrap(GlyphGrassGrid3D(width: width, depth: depth, density: 8, budget: budget))
                let count = min(budget, Int(width * depth * 8))
                XCTAssertEqual(grid.x.count, width < depth ? 1 : count)
                XCTAssertEqual(grid.z.count, width < depth ? count : 1)
                for axis in [grid.x, grid.z] {
                    XCTAssertEqual(axis.position(0, jitter: 0), -axis.length / 2)
                    XCTAssertEqual(axis.position(axis.count - 1, jitter: 1), axis.length / 2)
                }
            }
        }
        let strip = try XCTUnwrap(GlyphGrassGrid3D(width: 0.1, depth: 1000, density: 7.99, budget: 20_000))
        XCTAssertEqual(strip.z.count, 799)
        XCTAssertEqual(strip.z.position(798, jitter: 1), 500)
    }

    func testOrdinaryFieldsKeepSquareCellsAndIncompleteEdgesEmpty() throws {
        let grid = try XCTUnwrap(GlyphGrassGrid3D(width: 2.25, depth: 3.75, density: 4, budget: 100))
        XCTAssertEqual(grid.x.count, 4)
        XCTAssertEqual(grid.z.count, 7)
        XCTAssertEqual(grid.x.position(3, jitter: 0.5), 0.625)
        XCTAssertEqual(grid.z.position(6, jitter: 1), 1.625)
        XCTAssertNil(GlyphGrassGrid3D(width: 0.1, depth: 0.1, density: 8, budget: 10))
        XCTAssertNil(GlyphGrassGrid3D(width: 10, depth: 10, density: 0, budget: 10))
        XCTAssertNil(GlyphGrassGrid3D(width: 10, depth: 10, density: 8, budget: 0))
    }
}

import XCTest
@testable import LoomCore
@testable import LoomUI

final class PointerBindingPlanTests: XCTestCase {
    private final class Layer {}
    private typealias Binding = LoomPointerTransformBinding<Layer>
    private typealias Plan = LoomPointerBindingPlan<Layer>

    func testControlChangesReuseBindingWithoutResolvingColors() {
        let element = Element(node: 0, kind: .rect, scope: .empty)
        let layer = Layer()
        let colors = Value.list([.string("accent")])
        let previous = Binding(layer: layer, reference: element, specification: .record(["colors": colors]), colors: [.fallbackInk])
        element.updateStyle {
            $0.pointerTransform = .record(["colors": colors, "roll": .double(1.5), "frozen": .bool(true)])
        }

        guard case let .update(binding, controls) = Plan.make(for: element, layer: layer, previous: previous, resolveColor: unexpectedColor) else {
            return XCTFail()
        }
        XCTAssertTrue(binding === previous)
        XCTAssertEqual(controls, LoomPointerTransformControls(roll: 1.5, frozen: true))
    }

    func testSameSpecificationReplacesBindingWhenReferenceChanges() {
        let element = Element(node: 0, kind: .rect, scope: .empty)
        let parent = Element(node: 1, kind: .vstack, scope: .empty)
        let layer = Layer()
        element.parent = parent
        let specification = Value.record(["reference": .string("anchor")])
        parent.updateStyle { $0.id = "anchor" }
        element.updateStyle { $0.pointerTransform = specification }
        let previous = Binding(layer: layer, reference: parent, specification: specification)
        element.updateStyle { $0.id = "anchor" }

        guard case let .replace(binding, _, restoreBackground) = Plan.make(for: element, layer: layer, previous: previous, resolveColor: unexpectedColor) else {
            return XCTFail()
        }
        XCTAssertTrue(binding.reference === element)
        XCTAssertFalse(binding === previous)
        XCTAssertFalse(restoreBackground)
    }

    func testMissingReferenceRemovesBindingAndRestoresOnlyColoredBackground() {
        let element = Element(node: 0, kind: .rect, scope: .empty)
        let layer = Layer()
        element.updateStyle {
            $0.pointerTransform = .record(["reference": .string("missing"), "colors": .list([.string("accent")])])
        }
        let previous = Binding(layer: layer, reference: element, specification: .record([:]), colors: [.fallbackInk])

        guard case let .remove(restoreColored) = Plan.make(for: element, layer: layer, previous: previous, resolveColor: unexpectedColor),
              case let .remove(restoreUncolored) = Plan.make(for: element, layer: layer, previous: nil, resolveColor: unexpectedColor) else {
            return XCTFail()
        }
        XCTAssertTrue(restoreColored)
        XCTAssertFalse(restoreUncolored)
    }

    func testReplacementResolvesPaletteInOrderAndKeepsColoredBackground() {
        let element = Element(node: 0, kind: .rect, scope: .empty)
        let layer = Layer()
        let previous = Binding(layer: layer, reference: element, specification: .record([:]), colors: [.fallbackInk])
        element.updateStyle {
            $0.pointerTransform = .record(["colors": .list([.string("accent"), .string("#11223344"), .string("accent")])])
        }
        var resolved: [ColorRef] = []
        func resolveColor(_ ref: ColorRef) -> LoomColor? {
            resolved.append(ref)
            return .fallbackInk
        }

        guard case let .replace(binding, _, restoreBackground) = Plan.make(for: element, layer: layer, previous: previous, resolveColor: resolveColor) else {
            return XCTFail()
        }
        XCTAssertTrue(binding.hasColors)
        XCTAssertFalse(restoreBackground)
        XCTAssertEqual(resolved, [.token("accent"), .rgba(0x11223344), .token("accent")])
    }

    func testInvalidOrUnresolvedColorDiscardsWholePaletteAndRestoresBackground() {
        let element = Element(node: 0, kind: .rect, scope: .empty)
        let layer = Layer()
        let previous = Binding(layer: layer, reference: element, specification: .record([:]), colors: [.fallbackInk])
        let failures: [(Value, [ColorRef])] = [
            (.int(3), [.token("accent")]),
            (.string("missing"), [.token("accent"), .token("missing")]),
        ]
        for (invalid, expected) in failures {
            element.updateStyle {
                $0.pointerTransform = .record(["colors": .list([.string("accent"), invalid, .string("later")])])
            }
            var resolved: [ColorRef] = []
            func resolveColor(_ ref: ColorRef) -> LoomColor? {
                resolved.append(ref)
                return ref == .token("missing") ? nil : .fallbackInk
            }

            guard case let .replace(binding, _, restoreBackground) = Plan.make(for: element, layer: layer, previous: previous, resolveColor: resolveColor) else {
                return XCTFail()
            }
            XCTAssertFalse(binding.hasColors)
            XCTAssertTrue(restoreBackground)
            XCTAssertEqual(resolved, expected)
        }
    }

    func testMissingMalformedAndOutOfBoundsPaletteSkipResolution() {
        let element = Element(node: 0, kind: .rect, scope: .empty)
        let layer = Layer()
        let maxColors = LoomPointerTransformsPlan.maxColors
        let rejected: [Value] = [
            .record([:]),
            .record(["colors": .string("accent")]),
            .record(["colors": .list([])]),
            .record(["colors": .list(Array(repeating: .string("accent"), count: maxColors + 1))]),
        ]
        for specification in rejected {
            element.updateStyle { $0.pointerTransform = specification }
            guard case let .replace(binding, _, restoreBackground) = Plan.make(for: element, layer: layer, previous: nil, resolveColor: unexpectedColor) else {
                return XCTFail()
            }
            XCTAssertFalse(binding.hasColors)
            XCTAssertFalse(restoreBackground)
        }

        element.updateStyle {
            $0.pointerTransform = .record(["colors": .list(Array(repeating: .string("accent"), count: maxColors))])
        }
        var count = 0
        let plan = Plan.make(for: element, layer: layer, previous: nil) { _ in
            count += 1
            return .fallbackInk
        }
        guard case let .replace(binding, _, _) = plan else { return XCTFail() }
        XCTAssertTrue(binding.hasColors)
        XCTAssertEqual(count, maxColors)
    }

    private func unexpectedColor(_ ref: ColorRef) -> LoomColor? {
        XCTFail("Неожиданное разрешение цвета \(ref)")
        return nil
    }
}

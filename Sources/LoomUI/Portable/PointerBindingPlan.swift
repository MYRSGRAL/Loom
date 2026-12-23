import LoomCore

enum LoomPointerBindingPlan<Layer: AnyObject> {
    typealias Binding = LoomPointerTransformBinding<Layer>

    case remove(restoreBackground: Bool)
    case update(Binding, LoomPointerTransformControls)
    case replace(Binding, LoomPointerTransformControls, restoreBackground: Bool)

    static func make(for element: Element, layer: Layer, previous: Binding?, resolveColor: (ColorRef) -> LoomColor?) -> Self {
        let (specification, controls) = LoomPointerTransformControls.split(element.style.pointerTransform)
        guard let reference = LoomPointerTransformSpec.reference(in: specification, from: element) else {
            return .remove(restoreBackground: LoomPointerTransformsPlan.shouldRestoreBackground(hadColors: previous?.hasColors == true))
        }
        if let previous, LoomPointerTransformsPlan.shouldReuseBinding(
            sameSpecification: previous.specification == specification,
            sameReference: previous.reference === reference
        ) {
            return .update(previous, controls)
        }
        let colors = resolveColors(in: specification, resolveColor: resolveColor)
        let binding = Binding(layer: layer, reference: reference, specification: specification, colors: colors)
        let restoreBackground = LoomPointerHostPlan.shouldClearBackground(hadColors: previous?.hasColors == true, hasColors: binding.hasColors)
        return .replace(binding, controls, restoreBackground: restoreBackground)
    }

    private static func resolveColors(in specification: Value, resolveColor: (ColorRef) -> LoomColor?) -> [LoomColor] {
        guard case let .record(record) = specification, case let .list(items)? = record["colors"],
              LoomPointerTransformsPlan.validColorListCount(items.count) else { return [] }
        var colors: [LoomColor] = []
        colors.reserveCapacity(items.count)
        for item in items {
            guard let ref = ColorRef(item), let color = resolveColor(ref) else { return [] }
            colors.append(color)
        }
        return colors
    }
}

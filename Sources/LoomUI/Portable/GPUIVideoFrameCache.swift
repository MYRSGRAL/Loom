#if DEBUG || LOOM_BENCH || LOOM_PORTABLE
struct GPUIVideoFrameCache<Source: AnyObject, Image, Gravity> {
    struct Frame {
        fileprivate let buffer: AnyObject
        let image: Image
        let gravity: Gravity
        fileprivate(set) var drawn: Image?
    }

    private struct Entry {
        weak var source: Source?
        var frame: Frame
    }

    private var shown: [ObjectIdentifier: Entry] = [:]
    private var next: [ObjectIdentifier: Entry] = [:]

    mutating func beginFrame() {
        swap(&shown, &next)
        next.removeAll(keepingCapacity: true)
    }

    mutating func frame(of source: Source, displaying current: (buffer: AnyObject, image: () -> Image?, gravity: Gravity)?) -> Frame? {
        guard let current else { return nil }
        let id = ObjectIdentifier(source)
        let previous = shown[id]
        let known = previous?.source === source ? previous?.frame : nil
        let frame: Frame?
        if let known, known.buffer === current.buffer {
            frame = known
        } else if let image = current.image() {
            frame = Frame(buffer: current.buffer, image: image, gravity: current.gravity, drawn: known?.drawn)
        } else {
            frame = known
        }
        if let frame { next[id] = Entry(source: source, frame: frame) }
        return frame
    }

    mutating func drew(_ image: Image, of source: Source) {
        let id = ObjectIdentifier(source)
        guard next[id]?.source === source else { return }
        next[id]?.frame.drawn = image
    }
}
#endif

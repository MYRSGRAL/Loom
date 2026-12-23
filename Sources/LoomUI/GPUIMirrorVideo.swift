#if (DEBUG || LOOM_BENCH) && os(macOS)
import LoomCoreAnimationCA
import VideoToolbox

struct GPUIVideoFrame {
    let image: CGImage
    let gravity: LoomGravity
    let drawn: CGImage?
}

final class GPUIVideoFrames {
    static var plays: (CALayer) -> Bool = LoomVideoReadback.allowsCapture(of:)
    static var displayed: (CALayer) -> (buffer: AnyObject, image: () -> CGImage?, gravity: LoomGravity)? = GPUIVideoFrames.sampleBufferFrame

    private var cache = GPUIVideoFrameCache<CALayer, CGImage, LoomGravity>()

    func beginFrame() { cache.beginFrame() }

    func frame(of layer: CALayer) -> GPUIVideoFrame? {
        guard let frame = cache.frame(of: layer, displaying: Self.displayed(layer)) else { return nil }
        return GPUIVideoFrame(image: frame.image, gravity: frame.gravity, drawn: frame.drawn)
    }

    func drew(_ image: CGImage, of layer: CALayer) { cache.drew(image, of: layer) }

    private static func sampleBufferFrame(_ layer: CALayer) -> (buffer: AnyObject, image: () -> CGImage?, gravity: LoomGravity)? {
        guard let displayed = LoomVideoReadback.displayedBuffer(of: layer) else { return nil }
        let gravity: LoomGravity
        switch displayed.gravity {
        case .fill: gravity = .fill
        case .resize: gravity = .resize
        case .aspect: gravity = .aspect
        }
        let buffer = displayed.buffer
        return (buffer, { image(of: buffer) }, gravity)
    }

    private static func image(of buffer: CVPixelBuffer) -> CGImage? {
        var image: CGImage?
        guard VTCreateCGImageFromCVPixelBuffer(buffer, options: nil, imageOut: &image) == noErr else { return nil }
        return image
    }
}
#endif

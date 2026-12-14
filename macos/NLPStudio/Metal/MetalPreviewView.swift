import Metal
import MetalKit
import QuartzCore
import SwiftUI

/// SwiftUI host for the Metal editor preview (`MTKView`, paused/on-demand).
/// `imageRect` is in MTKView bounds points, origin top-left, y down (the
/// display rect of the zoomed/panned image inside this view); the renderer
/// converts the visible part to drawable pixels and remaps UVs like
/// `gpu_paint_clipped`. Any input change redraws via `setNeedsDisplay()`.
public struct MetalPreviewView: NSViewRepresentable {
    public var neg: MetalNegInput?
    public var view: MetalViewInput?
    public var local: MetalLocalInput?
    /// Before-side of the split view (same negative); nil = no split.
    public var beforeView: MetalViewInput?
    public var beforeLocal: MetalLocalInput?
    public var splitPosition: Float?
    public var overlay: MetalRgbaOverlayInput?
    public var imageRect: CGRect = .zero
    public var straightenDegrees: Float = 0
    /// Inject a shared renderer (e.g. for `renderOffscreen` parity tests).
    public var renderer: MetalPreviewRenderer?

    public init(neg: MetalNegInput? = nil, view: MetalViewInput? = nil,
                local: MetalLocalInput? = nil, beforeView: MetalViewInput? = nil,
                beforeLocal: MetalLocalInput? = nil, splitPosition: Float? = nil,
                overlay: MetalRgbaOverlayInput? = nil, imageRect: CGRect = .zero,
                straightenDegrees: Float = 0, renderer: MetalPreviewRenderer? = nil) {
        self.neg = neg; self.view = view; self.local = local
        self.beforeView = beforeView; self.beforeLocal = beforeLocal
        self.splitPosition = splitPosition; self.overlay = overlay
        self.imageRect = imageRect; self.straightenDegrees = straightenDegrees
        self.renderer = renderer
    }

    public final class Coordinator: NSObject {
        public let renderer: MetalPreviewRenderer
        public init(renderer: MetalPreviewRenderer?) {
            // makeCoordinator runs on the main actor (SwiftUI), like the renderer.
            self.renderer = renderer ?? MainActor.assumeIsolated { MetalPreviewRenderer() }
            super.init()
        }
    }

    public func makeCoordinator() -> Coordinator {
        Coordinator(renderer: renderer)
    }

    /// `EditorColor.canvas` as sRGB components; the Metal clear colour has to
    /// be linear for an sRGB drawable, while the layer colour is sRGB.
    private static var canvasSRGB: (red: CGFloat, green: CGFloat, blue: CGFloat) {
        (
            CGFloat((EditorColor.canvasHex >> 16) & 0xFF) / 255,
            CGFloat((EditorColor.canvasHex >> 8) & 0xFF) / 255,
            CGFloat(EditorColor.canvasHex & 0xFF) / 255
        )
    }

    private static var canvasClearColor: MTLClearColor {
        let c = canvasSRGB
        return MTLClearColor(red: srgbToLinear(c.red), green: srgbToLinear(c.green),
                             blue: srgbToLinear(c.blue), alpha: 1)
    }

    private static var canvasLayerColor: CGColor {
        let c = canvasSRGB
        return NSColor(srgbRed: c.red, green: c.green, blue: c.blue, alpha: 1).cgColor
    }

    private static func srgbToLinear(_ component: CGFloat) -> Double {
        let c = Double(component)
        return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
    }

    public func makeNSView(context: Context) -> MTKView {
        let mtk = MTKView()
        mtk.device = context.coordinator.renderer.device
        mtk.delegate = context.coordinator.renderer
        mtk.colorPixelFormat = .bgra8Unorm_srgb // linearTarget = true in renderer
        mtk.clearColor = Self.canvasClearColor
        mtk.depthStencilPixelFormat = .invalid
        mtk.framebufferOnly = true
        mtk.autoResizeDrawable = true
        mtk.isPaused = true
        mtk.enableSetNeedsDisplay = true
        mtk.autoresizingMask = [.width, .height]
        mtk.wantsLayer = true
        mtk.layer?.backgroundColor = Self.canvasLayerColor
        (mtk.layer as? CAMetalLayer)?.presentsWithTransaction = true
        return mtk
    }

    public func updateNSView(_ nsView: MTKView, context: Context) {
        (nsView.layer as? CAMetalLayer)?.presentsWithTransaction = true
        let renderer = context.coordinator.renderer
        renderer.mainNeg = neg; renderer.mainView = view; renderer.mainLocal = local
        renderer.beforeView = beforeView; renderer.beforeLocal = beforeLocal
        renderer.splitPosition = splitPosition; renderer.overlay = overlay
        renderer.straightenDegrees = straightenDegrees
        // Convert bounds points (top-left, y down) to drawable pixels.
        let bounds = nsView.bounds
        let drawable = nsView.drawableSize
        let scaleX = bounds.width > 0 && drawable.width > 0 ? drawable.width / bounds.width
            : (nsView.window?.backingScaleFactor ?? 2)
        let scaleY = bounds.height > 0 && drawable.height > 0 ? drawable.height / bounds.height
            : (nsView.window?.backingScaleFactor ?? 2)
        renderer.imageRect = CGRect(x: imageRect.minX * scaleX, y: imageRect.minY * scaleY,
                                    width: imageRect.width * scaleX, height: imageRect.height * scaleY)
        renderer.imageRectPoints = imageRect
        if drawable.width > 0, drawable.height > 0 {
            renderer.clipRect = CGRect(origin: .zero, size: drawable)
        }
        nsView.setNeedsDisplay(nsView.bounds) // setNeedsDisplay() on macOS
    }
}

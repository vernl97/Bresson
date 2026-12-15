import Metal
import MetalKit
import QuartzCore

/// Array- or FFI-lease-backed texel storage. Leased storage pins the Rust
/// allocation until this object deallocates, after which Metal has copied the
/// bytes into its own shared buffer (no intermediate Swift array).
public final class MetalTexelBuffer<Element>: @unchecked Sendable {
    public let count: Int
    private let pointer: UnsafeRawPointer?
    private let array: [Element]?
    private let release: (() -> Void)?

    public init(_ array: [Element]) {
        self.count = array.count
        self.pointer = nil
        self.array = array
        self.release = nil
    }

    public init(pointer: UnsafeRawPointer, count: Int, release: @escaping () -> Void) {
        self.count = count
        self.pointer = pointer
        self.array = nil
        self.release = release
    }

    public func withUnsafeBytes<R>(_ body: (UnsafeRawBufferPointer) throws -> R) rethrows -> R {
        if let pointer {
            return try body(UnsafeRawBufferPointer(start: pointer, count: count * MemoryLayout<Element>.stride))
        }
        if let array {
            return try array.withUnsafeBufferPointer { buf in
                try body(UnsafeRawBufferPointer(start: buf.baseAddress, count: buf.count * MemoryLayout<Element>.stride))
            }
        }
        return try body(UnsafeRawBufferPointer(start: nil, count: 0))
    }

    deinit { release?() }
}

/// RGBA32F negative densities, row-major top-to-bottom (Rust `NegData`).
public struct MetalNegInput: Sendable {
    public var id: UInt64; public var width: UInt32; public var height: UInt32; public var texels: MetalTexelBuffer<Float>
    public init(id: UInt64, width: UInt32, height: UInt32, texels: [Float]) { self.id = id; self.width = width; self.height = height; self.texels = MetalTexelBuffer(texels) }
    public init(id: UInt64, width: UInt32, height: UInt32, texels: MetalTexelBuffer<Float>) { self.id = id; self.width = width; self.height = height; self.texels = texels }
}
/// R32F dodge & burn stops (Rust `LocalData`); `.none` is the 1x1 id 0 map.
public struct MetalLocalInput: Sendable {
    public var id: UInt64; public var width: UInt32; public var height: UInt32; public var texels: MetalTexelBuffer<Float>
    public init(id: UInt64, width: UInt32, height: UInt32, texels: [Float]) { self.id = id; self.width = width; self.height = height; self.texels = MetalTexelBuffer(texels) }
    public init(id: UInt64, width: UInt32, height: UInt32, texels: MetalTexelBuffer<Float>) { self.id = id; self.width = width; self.height = height; self.texels = texels }
    public static let none = MetalLocalInput(id: 0, width: 1, height: 1, texels: [0])
}
/// Curve/look tables (Rust `ViewData`): `tables` = TABLE_LEN float4s, `look` =
/// strength/saturation/has-tables/identity, `out` = 3 output rows (luminance
/// weights in w), `localK` = print tone per stop of dodge & burn.
public struct MetalViewInput: Sendable {
    public var id: UInt64; public var tables: MetalTexelBuffer<SIMD4<Float>>; public var look: SIMD4<Float>
    public var out: [SIMD4<Float>]; public var localK: Float; public var lutMin: Float; public var lutMax: Float; public var lutSize: Float
    public init(id: UInt64, tables: [SIMD4<Float>], look: SIMD4<Float> = SIMD4(0, 1, 0, 1),
                out: [SIMD4<Float>] = [SIMD4(1, 0, 0, 0), SIMD4(0, 1, 0, 0), SIMD4(0, 0, 1, 0)],
                localK: Float = 0, lutMin: Float = -0.5, lutMax: Float = 4.5, lutSize: Float = 8192) {
        self.init(id: id, tables: MetalTexelBuffer(tables), look: look, out: out, localK: localK,
                  lutMin: lutMin, lutMax: lutMax, lutSize: lutSize)
    }
    public init(id: UInt64, tables: MetalTexelBuffer<SIMD4<Float>>, look: SIMD4<Float> = SIMD4(0, 1, 0, 1),
                out: [SIMD4<Float>] = [SIMD4(1, 0, 0, 0), SIMD4(0, 1, 0, 0), SIMD4(0, 0, 1, 0)],
                localK: Float = 0, lutMin: Float = -0.5, lutMax: Float = 4.5, lutSize: Float = 8192) {
        self.id = id; self.tables = tables; self.look = look; self.out = out; self.localK = localK
        self.lutMin = lutMin; self.lutMax = lutMax; self.lutSize = lutSize
    }
}
/// RGBA8 overlay texture (clipping / burn mask / spot visualization).
public struct MetalRgbaOverlayInput: Sendable {
    public var id: UInt64; public var width: UInt32; public var height: UInt32; public var texels: MetalTexelBuffer<UInt8>
    public init(id: UInt64, width: UInt32, height: UInt32, texels: [UInt8]) { self.id = id; self.width = width; self.height = height; self.texels = MetalTexelBuffer(texels) }
    public init(id: UInt64, width: UInt32, height: UInt32, texels: MetalTexelBuffer<UInt8>) { self.id = id; self.width = width; self.height = height; self.texels = texels }
}

/// Metal port of `GpuPreview` (src/app/gpu/mod.rs): caches textures/buffers
/// by id, slot 0 main / slot 1 before-side of split. `imageRect`/`clipRect`
/// are drawable-pixel coords, origin top-left y-down (egui `Rect` mirror);
/// an empty clip means the drawable bounds.
@MainActor
public final class MetalPreviewRenderer: NSObject, MTKViewDelegate {
    /// LUT_SIZE + 24*5*8 look grid + 11 grey knots (session/gpu_data.rs).
    public static let tableLength = 8192 + 24 * 5 * 8 + 11
    private struct Params {
        var uv: SIMD4<Float>; var out0: SIMD4<Float>; var out1: SIMD4<Float>
        var out2: SIMD4<Float>; var look: SIMD4<Float>; var lut: SIMD4<Float>; var size: SIMD4<Float>
    }
    private struct OverlayParams { var uv: SIMD4<Float> }
    private struct PipelineKey: Hashable { let formatRaw: UInt; let overlay: Bool }
    private final class Slot {
        var viewID: UInt64 = 0; var negID: UInt64 = 0; var localID: UInt64 = .max
        var tablesBuffer: MTLBuffer?; var paramsBuffer: MTLBuffer?; var negTexture: MTLTexture?; var localTexture: MTLTexture?
    }
    private struct Uploaded {
        let texture: MTLTexture
        let buffer: MTLBuffer?
    }
    public let device: MTLDevice?
    private let queue: MTLCommandQueue?; private let library: MTLLibrary?; private let overlaySampler: MTLSamplerState?
    private var previewPipelines: [PipelineKey: MTLRenderPipelineState] = [:]; private var overlayPipelines: [PipelineKey: MTLRenderPipelineState] = [:]
    private var negCache: [UInt64: Uploaded] = [:]; private var localCache: [UInt64: Uploaded] = [:]; private var overlayCache: [UInt64: Uploaded] = [:]
    /// Small triple-buffered overlay UV buffers reused across draws.
    private var overlayParamsBuffers: [MTLBuffer] = []; private var overlayParamsIndex = 0
    private var slots: [UInt8: Slot] = [:]
    public var mainNeg: MetalNegInput?; public var mainView: MetalViewInput?; public var mainLocal: MetalLocalInput?
    public var beforeView: MetalViewInput?; public var beforeLocal: MetalLocalInput?
    /// Nil = no split; otherwise 0...1 (`split_pos`, clamped 0.02...0.98 upstream).
    public var splitPosition: Float?; public var overlay: MetalRgbaOverlayInput?
    public var imageRect: CGRect = .zero; public var clipRect: CGRect = .zero
    /// Image rect in view points (top-left origin); converted to pixels at draw time.
    public var imageRectPoints: CGRect?
    public var straightenDegrees: Float = 0

    public init(device: MTLDevice? = MTLCreateSystemDefaultDevice()) {
        self.device = device; self.queue = device?.makeCommandQueue(); self.library = device.flatMap(Self.loadLibrary)
        let samplerDesc = MTLSamplerDescriptor()
        samplerDesc.minFilter = .linear; samplerDesc.magFilter = .linear
        samplerDesc.sAddressMode = .clampToEdge; samplerDesc.tAddressMode = .clampToEdge
        self.overlaySampler = device?.makeSamplerState(descriptor: samplerDesc)
        super.init()
    }
    private static func loadLibrary(device: MTLDevice) -> MTLLibrary? {
        if let lib = device.makeDefaultLibrary() { return lib }
        for bundle in [Bundle.main, Bundle(for: MetalPreviewRenderer.self)] {
            if let url = bundle.url(forResource: "default", withExtension: "metallib"),
               let lib = try? device.makeLibrary(URL: url) { return lib }
        }
        return nil
    }

    // MARK: Uploads (cached by id, like GpuPreview::prepare)
    /// One copy from the borrowed Rust buffer into a shared MTLBuffer, then a
    /// texture view over that buffer (no intermediate Swift array, no second
    /// CPU copy). Falls back to `replace` if buffer-backed textures are
    /// unavailable for the format.
    private func makeUploadedTexture(device: MTLDevice, format: MTLPixelFormat, w: UInt32, h: UInt32,
                                     bytesPerRow: Int, byteCount: Int, label: String,
                                     source: UnsafeRawPointer) -> Uploaded? {
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: Int(w), height: Int(h), mipmapped: false)
        d.usage = [.shaderRead]; d.storageMode = .shared
        // Buffer-backed textures require 16-byte aligned rows; otherwise fall
        // back to a direct texture replace from the same borrowed bytes.
        if bytesPerRow % 16 == 0,
           let buffer = device.makeBuffer(bytes: source, length: byteCount, options: .storageModeShared) {
            buffer.label = "\(label) buffer"
            if let tex = buffer.makeTexture(descriptor: d, offset: 0, bytesPerRow: bytesPerRow) {
                tex.label = label
                return Uploaded(texture: tex, buffer: buffer)
            }
        }
        guard let tex = device.makeTexture(descriptor: d) else { return nil }
        tex.label = label
        tex.replace(region: MTLRegionMake2D(0, 0, Int(w), Int(h)), mipmapLevel: 0,
                    withBytes: source, bytesPerRow: bytesPerRow)
        return Uploaded(texture: tex, buffer: nil)
    }
    public func upload(neg: MetalNegInput) -> MTLTexture? {
        guard neg.width > 0, neg.height > 0, neg.texels.count >= Int(neg.width) * Int(neg.height) * 4 else { return nil }
        if let cached = negCache[neg.id] { return cached.texture }
        guard let device else { return nil }
        let w = Int(neg.width), h = Int(neg.height)
        let uploaded = neg.texels.withUnsafeBytes { raw -> Uploaded? in
            guard let b = raw.baseAddress else { return nil }
            return makeUploadedTexture(device: device, format: .rgba32Float, w: neg.width, h: neg.height,
                                       bytesPerRow: w * 16, byteCount: w * h * 16,
                                       label: "preview negative", source: b)
        }
        if let uploaded { negCache[neg.id] = uploaded; return uploaded.texture }
        return nil
    }
    public func upload(local: MetalLocalInput) -> MTLTexture? {
        guard local.width > 0, local.height > 0, local.texels.count >= Int(local.width) * Int(local.height) else { return nil }
        if let cached = localCache[local.id] { return cached.texture }
        guard let device else { return nil }
        let w = Int(local.width), h = Int(local.height)
        let uploaded = local.texels.withUnsafeBytes { raw -> Uploaded? in
            guard let b = raw.baseAddress else { return nil }
            return makeUploadedTexture(device: device, format: .r32Float, w: local.width, h: local.height,
                                       bytesPerRow: w * 4, byteCount: w * h * 4,
                                       label: "preview dodge & burn", source: b)
        }
        if let uploaded { localCache[local.id] = uploaded; return uploaded.texture }
        return nil
    }
    public func upload(overlay: MetalRgbaOverlayInput) -> MTLTexture? {
        guard overlay.width > 0, overlay.height > 0, overlay.texels.count >= Int(overlay.width) * Int(overlay.height) * 4 else { return nil }
        if let cached = overlayCache[overlay.id] { return cached.texture }
        guard let device else { return nil }
        let w = Int(overlay.width), h = Int(overlay.height)
        // sRGB format: sampled decoded to linear, re-encoded by the sRGB
        // drawable on write, so overlay colours round-trip unchanged.
        let uploaded = overlay.texels.withUnsafeBytes { raw -> Uploaded? in
            guard let b = raw.baseAddress else { return nil }
            return makeUploadedTexture(device: device, format: .rgba8Unorm_srgb, w: overlay.width, h: overlay.height,
                                       bytesPerRow: w * 4, byteCount: w * h * 4,
                                       label: "preview overlay", source: b)
        }
        if let uploaded { overlayCache[overlay.id] = uploaded; return uploaded.texture }
        return nil
    }

    /// Upload changed data and keep the slot current (mirrors `prepare`).
    public func prepare(slot: UInt8, neg: MetalNegInput, view: MetalViewInput, local: MetalLocalInput?, uv: SIMD4<Float>, linearTarget: Bool) {
        let local = local ?? .none
        let negWasCached = negCache[neg.id] != nil
        let localWasCached = localCache[local.id] != nil
        guard let device, let negTex = upload(neg: neg), let localTex = upload(local: local) else { return }
        let s = slotState(slot)
        let slotChanged = s.negID != neg.id || s.localID != local.id
        s.negTexture = negTex; s.localTexture = localTex; s.negID = neg.id; s.localID = local.id
        let needTables = s.viewID != view.id
        let needTableBuffer = s.tablesBuffer == nil || (s.tablesBuffer?.length ?? 0) < view.tables.count * 16
        if needTables || needTableBuffer {
            if needTableBuffer {
                s.tablesBuffer = device.makeBuffer(length: max(16, view.tables.count * 16), options: .storageModeShared); s.tablesBuffer?.label = "preview tables"
            }
            view.tables.withUnsafeBytes { raw in if let b = raw.baseAddress { s.tablesBuffer?.contents().copyMemory(from: b, byteCount: raw.count) } }
            s.viewID = view.id
        }
        if s.paramsBuffer == nil { s.paramsBuffer = device.makeBuffer(length: MemoryLayout<Params>.size, options: .storageModeShared); s.paramsBuffer?.label = "preview params" }
        func row(_ i: Int, _ fb: SIMD4<Float>) -> SIMD4<Float> { view.out.indices.contains(i) ? view.out[i] : fb }
        var params = Params(uv: uv, out0: row(0, SIMD4(1, 0, 0, 0)), out1: row(1, SIMD4(0, 1, 0, 0)), out2: row(2, SIMD4(0, 0, 1, 0)), look: view.look,
                            lut: SIMD4(view.lutMin, view.lutMax, view.lutSize, linearTarget ? 1 : 0), size: SIMD4(Float(neg.width), Float(neg.height), view.localK, straightenDegrees))
        withUnsafeBytes(of: &params) { raw in if let b = raw.baseAddress { s.paramsBuffer?.contents().copyMemory(from: b, byteCount: raw.count) } }
        // Prune only when an upload added a texture or a slot switched ids.
        if !negWasCached || !localWasCached || slotChanged { pruneUnusedCaches() }
    }
    private func slotState(_ slot: UInt8) -> Slot { if let s = slots[slot] { return s }; let s = Slot(); slots[slot] = s; return s }
    /// Keep only locals/negatives a slot still draws (id 0 local always kept).
    private func pruneUnusedCaches() {
        let usedNeg = Set(slots.values.map(\.negID)); let usedLocal = Set(slots.values.map(\.localID)).union([0])
        negCache = negCache.filter { usedNeg.contains($0.key) }; localCache = localCache.filter { usedLocal.contains($0.key) }
        if let overlay { overlayCache = overlayCache.filter { $0.key == overlay.id } }
    }

    // MARK: Pipelines
    private static func isLinearTarget(_ format: MTLPixelFormat) -> Bool { format == .bgra8Unorm_srgb || format == .rgba8Unorm_srgb }
    private func pipeline(format: MTLPixelFormat, overlay: Bool) -> MTLRenderPipelineState? {
        let key = PipelineKey(formatRaw: format.rawValue, overlay: overlay)
        if let cached = (overlay ? overlayPipelines[key] : previewPipelines[key]) { return cached }
        guard let library,
              let vs = library.makeFunction(name: overlay ? "overlay_vs" : "preview_vs"),
              let fs = library.makeFunction(name: overlay ? "overlay_fs" : "preview_fs") else { return nil }
        let d = MTLRenderPipelineDescriptor(); d.label = overlay ? "overlay" : "preview"; d.vertexFunction = vs; d.fragmentFunction = fs
        let attach = d.colorAttachments[0]; attach?.pixelFormat = format
        if overlay {
            attach?.isBlendingEnabled = true; attach?.rgbBlendOperation = .add
            attach?.sourceRGBBlendFactor = .sourceAlpha; attach?.destinationRGBBlendFactor = .oneMinusSourceAlpha
            attach?.sourceAlphaBlendFactor = .one; attach?.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        }
        guard let pipe = try? device?.makeRenderPipelineState(descriptor: d) else { return nil }
        if overlay { overlayPipelines[key] = pipe } else { previewPipelines[key] = pipe }; return pipe
    }

    // MARK: Viewport / UV clipping (gpu_paint_clipped in paint.rs)
    /// Visible part of `imageRect` in `clipRect`, UVs remapped from `part`
    /// (u0,v0,u1,v1) exactly as `gpu_paint_clipped` does.
    public static func clippedUV(imageRect: CGRect, clipRect: CGRect, part: SIMD4<Float>) -> (vis: CGRect, uv: SIMD4<Float>)? {
        guard imageRect.width > 0, imageRect.height > 0 else { return nil }
        let vis = imageRect.intersection(clipRect); guard vis.width > 0, vis.height > 0 else { return nil }
        func lerp(_ a: Float, _ b: Float, _ t: Float) -> Float { a + (b - a) * t }
        let fx0 = Float((vis.minX - imageRect.minX) / imageRect.width), fy0 = Float((vis.minY - imageRect.minY) / imageRect.height)
        let fx1 = Float((vis.maxX - imageRect.minX) / imageRect.width), fy1 = Float((vis.maxY - imageRect.minY) / imageRect.height)
        return (vis, SIMD4(lerp(part.x, part.z, fx0), lerp(part.y, part.w, fy0), lerp(part.x, part.z, fx1), lerp(part.y, part.w, fy1)))
    }
    private func viewport(for vis: CGRect, drawableSize: CGSize) -> MTLViewport {
        // Metal viewport originY is top-left (same y-down convention as vis).
        MTLViewport(originX: Double(vis.minX), originY: Double(vis.minY), width: Double(vis.width), height: Double(vis.height), znear: 0, zfar: 1)
    }
    private func encodePreview(slot: UInt8, neg: MetalNegInput, view: MetalViewInput, local: MetalLocalInput?, part: SIMD4<Float>,
                               rect: CGRect, clip: CGRect, drawableSize: CGSize, in pass: MTLRenderCommandEncoder, format: MTLPixelFormat) {
        guard let clipped = Self.clippedUV(imageRect: rect, clipRect: clip, part: part), let pipe = pipeline(format: format, overlay: false) else { return }
        prepare(slot: slot, neg: neg, view: view, local: local, uv: clipped.uv, linearTarget: Self.isLinearTarget(format))
        guard let s = slots[slot], let params = s.paramsBuffer, let tables = s.tablesBuffer, let negTex = s.negTexture, let localTex = s.localTexture else { return }
        pass.setViewport(viewport(for: clipped.vis, drawableSize: drawableSize)); pass.setRenderPipelineState(pipe)
        pass.setFragmentBuffer(params, offset: 0, index: 0); pass.setFragmentTexture(negTex, index: 0)
        pass.setFragmentTexture(localTex, index: 1); pass.setFragmentBuffer(tables, offset: 0, index: 1)
        pass.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
    }
    private func overlayParamsBuffer(uv: SIMD4<Float>) -> MTLBuffer? {
        guard let device else { return nil }
        let length = MemoryLayout<OverlayParams>.size
        while overlayParamsBuffers.count < 3 {
            guard let buffer = device.makeBuffer(length: length, options: .storageModeShared) else { return nil }
            buffer.label = "preview overlay params"
            overlayParamsBuffers.append(buffer)
        }
        let buffer = overlayParamsBuffers[overlayParamsIndex]
        overlayParamsIndex = (overlayParamsIndex + 1) % overlayParamsBuffers.count
        var params = OverlayParams(uv: uv)
        withUnsafeBytes(of: &params) { raw in
            if let b = raw.baseAddress { buffer.contents().copyMemory(from: b, byteCount: raw.count) }
        }
        return buffer
    }
    private func encodeOverlay(_ ov: MetalRgbaOverlayInput, rect: CGRect, clip: CGRect, drawableSize: CGSize, in pass: MTLRenderCommandEncoder, format: MTLPixelFormat) {
        let overlayWasCached = overlayCache[ov.id] != nil
        guard let clipped = Self.clippedUV(imageRect: rect, clipRect: clip, part: SIMD4(0, 0, 1, 1)),
              let tex = upload(overlay: ov), let sampler = overlaySampler,
              let pipe = pipeline(format: format, overlay: true),
              let buffer = overlayParamsBuffer(uv: clipped.uv) else { return }
        if !overlayWasCached { overlayCache = overlayCache.filter { $0.key == ov.id } }
        pass.setViewport(viewport(for: clipped.vis, drawableSize: drawableSize)); pass.setRenderPipelineState(pipe)
        pass.setFragmentTexture(tex, index: 0); pass.setFragmentSamplerState(sampler, index: 0); pass.setFragmentBuffer(buffer, offset: 0, index: 0)
        pass.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
    }

    // MARK: MTKViewDelegate
    public func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) { view.needsDisplay = true }
    public func draw(in view: MTKView) {
        guard let queue, let drawable = view.currentDrawable, let desc = view.currentRenderPassDescriptor,
              let cmd = queue.makeCommandBuffer(), let pass = cmd.makeRenderCommandEncoder(descriptor: desc) else { return }
        cmd.label = "preview"
        let format = desc.colorAttachments[0].texture?.pixelFormat ?? view.colorPixelFormat
        var clip = (clipRect.width > 0 && clipRect.height > 0) ? clipRect : CGRect(origin: .zero, size: view.drawableSize)
        var imageRect = self.imageRect
        // Resize can reach draw before updateNSView refreshes the cached pixel
        // rects; re-derive them from the live bounds so the photo fills the new size.
        if let pts = imageRectPoints, view.bounds.width > 0, view.bounds.height > 0 {
            let sx = view.drawableSize.width / view.bounds.width, sy = view.drawableSize.height / view.bounds.height
            imageRect = CGRect(x: pts.minX * sx, y: pts.minY * sy, width: pts.width * sx, height: pts.height * sy)
            clip = CGRect(origin: .zero, size: view.drawableSize)
        }
        if let neg = mainNeg, let mainView {
            encodePreview(slot: 0, neg: neg, view: mainView, local: mainLocal, part: SIMD4(0, 0, 1, 1),
                          rect: imageRect, clip: clip, drawableSize: view.drawableSize, in: pass, format: format)
            if let split = splitPosition, let beforeView {
                let k = min(max(split, 0), 1)
                let left = CGRect(x: imageRect.minX, y: imageRect.minY, width: imageRect.width * CGFloat(k), height: imageRect.height)
                encodePreview(slot: 1, neg: neg, view: beforeView, local: beforeLocal, part: SIMD4(0, 0, k, 1),
                              rect: left, clip: clip, drawableSize: view.drawableSize, in: pass, format: format)
            }
            if let overlay { encodeOverlay(overlay, rect: imageRect, clip: clip, drawableSize: view.drawableSize, in: pass, format: format) }
        }
        pass.endEncoding()
        cmd.present(drawable)
        cmd.commit()
    }

    // MARK: Offscreen parity renders
    /// Renders into `.rgba8Unorm` (shader encodes sRGB), reads back RGB8
    /// bytes, for deterministic Metal-vs-CPU parity tests.
    public func renderOffscreen(neg: MetalNegInput, view: MetalViewInput, local: MetalLocalInput?) -> [UInt8]? {
        guard let device, let queue, neg.width > 0, neg.height > 0, let pipe = pipeline(format: .rgba8Unorm, overlay: false) else { return nil }
        prepare(slot: 0, neg: neg, view: view, local: local, uv: SIMD4(0, 0, 1, 1), linearTarget: false)
        guard let s = slots[0], let params = s.paramsBuffer, let tables = s.tablesBuffer, let negTex = s.negTexture,
              let localTex = s.localTexture, let cmd = queue.makeCommandBuffer() else { return nil }
        let w = Int(neg.width), h = Int(neg.height)
        let desc = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: w, height: h, mipmapped: false)
        desc.usage = [.renderTarget, .shaderRead]; desc.storageMode = .shared
        guard let target = device.makeTexture(descriptor: desc) else { return nil }; target.label = "preview offscreen"
        let rp = MTLRenderPassDescriptor(); rp.colorAttachments[0].texture = target
        rp.colorAttachments[0].loadAction = .clear; rp.colorAttachments[0].storeAction = .store
        rp.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 1)
        guard let pass = cmd.makeRenderCommandEncoder(descriptor: rp) else { return nil }
        pass.setViewport(MTLViewport(originX: 0, originY: 0, width: Double(w), height: Double(h), znear: 0, zfar: 1)); pass.setRenderPipelineState(pipe)
        pass.setFragmentBuffer(params, offset: 0, index: 0); pass.setFragmentTexture(negTex, index: 0)
        pass.setFragmentTexture(localTex, index: 1); pass.setFragmentBuffer(tables, offset: 0, index: 1)
        pass.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3); pass.endEncoding()
        let padded = ((w * 4 + 255) / 256) * 256
        guard let outBuf = device.makeBuffer(length: padded * h, options: .storageModeShared), let blit = cmd.makeBlitCommandEncoder() else { return nil }
        blit.copy(from: target, sourceSlice: 0, sourceLevel: 0, sourceOrigin: MTLOrigin(x: 0, y: 0, z: 0),
                  sourceSize: MTLSize(width: w, height: h, depth: 1), to: outBuf, destinationOffset: 0,
                  destinationBytesPerRow: padded, destinationBytesPerImage: padded * h)
        blit.endEncoding(); cmd.commit(); cmd.waitUntilCompleted(); guard cmd.error == nil else { return nil }
        var out = [UInt8](repeating: 0, count: w * h * 3)
        outBuf.contents().withMemoryRebound(to: UInt8.self, capacity: padded * h) { ptr in
            for y in 0..<h {
                for x in 0..<w {
                    let src = y * padded + x * 4, dst = (y * w + x) * 3
                    out[dst] = ptr[src]; out[dst + 1] = ptr[src + 1]; out[dst + 2] = ptr[src + 2]
                }
            }
        }
        return out
    }
    public func renderOffscreen(neg: MetalNegInput, view: MetalViewInput) -> [UInt8]? { renderOffscreen(neg: neg, view: view, local: nil) }
}

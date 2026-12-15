import AppKit
import Foundation
import NlpStudioFFI

/// Safe `@MainActor` wrapper around the Rust `FfiHandle` (nlp_studio.h).
/// All handle access is main-actor confined; the C wake callback hops to
/// the main queue and fires `onWake`. Borrowed image views are copied
/// into Swift arrays/images before returning (they are only valid until
/// the next preview update / release).
@MainActor
final class NlpBridge {
    /// Called on the main actor when background session work finishes.
    var onWake: (() -> Void)?

    /// `nonisolated(unsafe)` so `deinit` (nonisolated) can flush + free;
    /// every other access is main-actor isolated.
    nonisolated(unsafe) var handle: OpaquePointer?

    /// Weak indirection so background Rust wake callbacks can never retain
    /// a deallocating `NlpBridge`. Coalesces bursts of wakes into at most one
    /// pending main-queue turn.
    private final class WakeBox: @unchecked Sendable {
        weak var bridge: NlpBridge?
        private let lock = NSLock()
        private var scheduled = false

        init(_ bridge: NlpBridge) { self.bridge = bridge }

        func scheduleWake() {
            lock.lock()
            if scheduled {
                lock.unlock()
                return
            }
            scheduled = true
            lock.unlock()
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.lock.withLock { self.scheduled = false }
                self.bridge?.onWake?()
            }
        }
    }
    private nonisolated(unsafe) var wakeBox: Unmanaged<WakeBox>?

    private static let wakeCallback: @convention(c) (UnsafeMutableRawPointer?) -> Void = { ctx in
        guard let ctx else { return }
        let box = Unmanaged<WakeBox>.fromOpaque(ctx).takeUnretainedValue()
        box.scheduleWake()
    }

    init(configDir: String? = nil, openPath: String? = nil) {
        let box = Unmanaged.passRetained(WakeBox(self))
        wakeBox = box
        handle = Self.withCString(configDir) { config in
            Self.withCString(openPath) { open in
                nlp_session_new(config, open, Self.wakeCallback, box.toOpaque())
            }
        }
        if let handle { nlp_set_time(handle, CFAbsoluteTimeGetCurrent()) }
    }

    /// An inert bridge for SwiftUI previews: no Rust session is created and
    /// every FFI call no-ops (`handle == nil`).
    init(previewOnly: Bool) {
        _ = previewOnly
        handle = nil
    }

    deinit {
        wakeBox?.takeUnretainedValue().bridge = nil
        if let handle {
            nlp_flush_on_close(handle)
            nlp_session_free(handle)
        }
        if let box = wakeBox {
            let retained = box.takeRetainedValue()
            Task { @MainActor in
                withExtendedLifetime(retained) {}
            }
        }
    }

    private static func withCString<T>(_ s: String?, _ body: (UnsafePointer<CChar>?) -> T) -> T {
        if let s { return s.withCString(body) }
        return body(nil)
    }

    // MARK: JSON plumbing

    private let jsonDecoder = JSONDecoder()
    private let jsonEncoder = JSONEncoder()

    func takeString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
        guard let ptr else { return nil }
        defer { nlp_string_free(ptr) }
        return String(cString: ptr)
    }

    func decode<T: Decodable>(_ type: T.Type, from json: String?) -> T? {
        guard let json, let data = json.data(using: .utf8) else { return nil }
        return try? jsonDecoder.decode(type, from: data)
    }

    func encode<T: Encodable>(_ value: T) -> String? {
        guard let data = try? jsonEncoder.encode(value) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// The `Encodable` value as a `[String: Any]` JSON object (for actions).
    func jsonObject<T: Encodable>(_ value: T) -> [String: Any]? {
        guard let data = try? jsonEncoder.encode(value),
              let obj = try? JSONSerialization.jsonObject(with: data),
              let dict = obj as? [String: Any] else { return nil }
        return dict
    }

    // MARK: Session driving

    func setTime(_ time: Double) {
        guard let handle else { return }
        nlp_set_time(handle, time)
    }

    func flushOnClose() {
        guard let handle else { return }
        nlp_flush_on_close(handle)
    }

    @discardableResult
    func dispatch(json: String) -> Bool {
        guard let handle else { return false }
        return json.withCString { nlp_dispatch_json(handle, $0) }
    }

    @discardableResult
    func dispatch(_ action: [String: Any]) -> Bool {
        guard let data = try? JSONSerialization.data(withJSONObject: action),
              let json = String(data: data, encoding: .utf8) else { return false }
        return dispatch(json: json)
    }

    @discardableResult
    func dispatch<T: Encodable>(_ action: T) -> Bool {
        guard let json = encode(action) else { return false }
        return dispatch(json: json)
    }

    func tick(visible: [Int], negativesShown: Bool) {
        guard let handle else { return }
        nlp_set_time(handle, CFAbsoluteTimeGetCurrent())
        if visible.isEmpty {
            nlp_tick(handle, nil, 0, negativesShown)
            return
        }
        visible.withUnsafeBufferPointer { buf in
            nlp_tick(handle, buf.baseAddress, buf.count, negativesShown)
        }
    }

    /// Cheap revisions used to skip full snapshot JSON work when nothing
    /// the snapshot exposes has changed. Preview fields (histogram, curves,
    /// preview size, GPU ids) change outside the session revision, so the
    /// editor snapshot also keys on `previewEpoch`.
    func sessionRevision() -> UInt64? {
        guard let handle else { return nil }
        return nlp_session_revision(handle)
    }

    func snapshotStamp() -> SessionSnapshotStamp? {
        guard let handle else { return nil }
        return SessionSnapshotStamp(revision: nlp_session_revision(handle),
                                    previewEpoch: nlp_preview_epoch(handle))
    }

    func rollSnapshot() -> WireRollSnapshot? {
        guard let handle else { return nil }
        return decode(WireRollSnapshot.self, from: takeString(nlp_roll_snapshot_json(handle)))
    }

    func editorSnapshot() -> WireEditorSnapshot? {
        guard let handle else { return nil }
        return decode(WireEditorSnapshot.self, from: takeString(nlp_editor_snapshot_json(handle)))
    }

    func takeEvents() -> [WireSessionEvent] {
        guard let handle else { return [] }
        return decode([WireSessionEvent].self, from: takeString(nlp_take_events_json(handle))) ?? []
    }

    func presetsCatalog() -> WirePresetsCatalog? {
        decode(WirePresetsCatalog.self, from: takeString(nlp_presets_json()))
    }

    func exportPreviewName(index: Int, settings: WireExportSettings) -> (fileName: String, outputDir: String)? {
        guard let handle, let json = encode(settings) else { return nil }
        let text = json.withCString { nlp_export_preview_name_json(handle, index, $0) }
        guard let reply = decode(ExportPreviewNameReply.self, from: takeString(text)) else { return nil }
        return (reply.file_name, reply.output_dir)
    }

    // MARK: Preview

    func invalidatePreview() {
        guard let handle else { return }
        nlp_invalidate_preview(handle)
    }

    func updatePreview(index: Int, dragging: Bool = false, cropping: Bool = false,
                       before: Bool = false, split: Bool = false,
                       clipShadows: Bool = false, clipHighlights: Bool = false,
                       gpu: Bool = true, overrideSettings: WireSettings? = nil) -> WirePreviewUpdateReply? {
        guard let handle else { return nil }
        let req = UpdatePreviewRequest(index: index, dragging: dragging, cropping: cropping,
                                       before: before, split: split,
                                       clip_shadows: clipShadows, clip_highlights: clipHighlights,
                                       gpu: gpu, override_settings: overrideSettings)
        guard let json = encode(req) else { return nil }
        let text = json.withCString { nlp_update_preview_json(handle, $0) }
        return decode(WirePreviewUpdateReply.self, from: takeString(text))
    }

    func getGpuNeg() -> MetalNegInput? {
        guard let handle else { return nil }
        var out = NlpNegDataView()
        guard let lease = nlp_acquire_gpu_neg(handle, &out) else { return nil }
        guard let ptr = out.ptr, out.width > 0, out.height > 0 else {
            nlp_lease_free(lease)
            return nil
        }
        let count = min(Int(out.len), Int(out.width) * Int(out.height) * 4)
        guard count > 0 else { nlp_lease_free(lease); return nil }
        let texels = MetalTexelBuffer<Float>(pointer: UnsafeRawPointer(ptr), count: count,
                                             release: { nlp_lease_free(lease) })
        return MetalNegInput(id: out.id, width: out.width, height: out.height, texels: texels)
    }

    func getGpuView(before: Bool) -> MetalViewInput? {
        guard let handle else { return nil }
        var out = NlpGpuViewData()
        guard let lease = nlp_acquire_gpu_view(handle, before, &out) else { return nil }
        let tables: MetalTexelBuffer<SIMD4<Float>>
        if let ptr = out.tables_ptr, out.tables_len >= 4 {
            tables = MetalTexelBuffer<SIMD4<Float>>(
                pointer: UnsafeRawPointer(ptr), count: Int(out.tables_len) / 4,
                release: { nlp_lease_free(lease) })
        } else {
            nlp_lease_free(lease)
            tables = MetalTexelBuffer<SIMD4<Float>>([])
        }
        func v4(_ a: (Float, Float, Float, Float)) -> SIMD4<Float> { SIMD4<Float>(a.0, a.1, a.2, a.3) }
        return MetalViewInput(id: out.id, tables: tables, look: v4(out.look),
                              out: [v4(out.out0), v4(out.out1), v4(out.out2)],
                              localK: out.local_k, lutMin: out.lut_dmin, lutMax: out.lut_dmax,
                              lutSize: Float(out.lut_size))
    }

    func getGpuLocal(before: Bool) -> MetalLocalInput? {
        guard let handle else { return nil }
        var out = NlpLocalDataView()
        guard let lease = nlp_acquire_gpu_local(handle, before, &out) else { return nil }
        guard let ptr = out.ptr, out.width > 0, out.height > 0 else {
            nlp_lease_free(lease)
            return nil
        }
        let count = min(Int(out.len), Int(out.width) * Int(out.height))
        guard count > 0 else { nlp_lease_free(lease); return nil }
        let texels = MetalTexelBuffer<Float>(pointer: UnsafeRawPointer(ptr), count: count,
                                             release: { nlp_lease_free(lease) })
        return MetalLocalInput(id: out.id, width: out.width, height: out.height, texels: texels)
    }

    func getImageRgba(id: UInt64) -> MetalRgbaOverlayInput? {
        leasedRgbaInput(id)
    }

    /// RGB8 registry image as an `NSImage` (thumbnails / CPU fallback).
    func getImageRgbCGImage(id: UInt64) -> NSImage? {
        guard let handle else { return nil }
        var out = NlpRgbImageView()
        guard nlp_get_image_rgb(handle, id, &out), let ptr = out.ptr, out.width > 0, out.height > 0 else { return nil }
        let w = Int(out.width), h = Int(out.height), row = w * 3
        let count = min(Int(out.len), row * h)
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h,
                                         bitsPerSample: 8, samplesPerPixel: 3, hasAlpha: false,
                                         isPlanar: false, colorSpaceName: .deviceRGB,
                                         bytesPerRow: row, bitsPerPixel: 24),
              let data = rep.bitmapData else { return nil }
        memcpy(data, ptr, count)
        let image = NSImage(size: NSSize(width: w, height: h))
        image.addRepresentation(rep)
        return image
    }

    func renderCpuReferenceRgb(index: Int) -> (width: Int, height: Int, rgb: [UInt8])? {
        guard let handle else { return nil }
        var out = NlpRgbImageView()
        guard nlp_render_cpu_reference_rgb(handle, index, &out), let ptr = out.ptr,
              out.width > 0, out.height > 0 else { return nil }
        let count = min(Int(out.len), Int(out.width) * Int(out.height) * 3)
        guard count > 0 else { return nil }
        return (Int(out.width), Int(out.height), [UInt8](UnsafeBufferPointer(start: ptr, count: count)))
    }

    @discardableResult
    func releaseImage(id: UInt64) -> Bool {
        guard let handle else { return false }
        return nlp_release_image(handle, id)
    }

    private func readoutFields(u: Float, v: Float) -> NlpReadout? {
        guard let handle else { return nil }
        var out = NlpReadout()
        guard nlp_readout(handle, u, v, &out), out.valid != 0 else { return nil }
        return out
    }

    private func formatReadout(_ out: NlpReadout) -> String {
        var text = "RGB \(out.r) \(out.g) \(out.b)"
        if out.has_density != 0 {
            let d0 = Double(out.d0).formatted(.number.precision(.fractionLength(2)))
            let d1 = Double(out.d1).formatted(.number.precision(.fractionLength(2)))
            let d2 = Double(out.d2).formatted(.number.precision(.fractionLength(2)))
            text += "  ·  D \(d0) \(d1) \(d2)"
        }
        return text
    }

    func readoutText(u: Float, v: Float) -> String? {
        guard let out = readoutFields(u: u, v: v) else { return nil }
        return formatReadout(out)
    }

    func readout(u: Float, v: Float) -> WireReadout? {
        guard let out = readoutFields(u: u, v: v) else { return nil }
        let hasDensity = out.has_density != 0
        let density: [Float]? = hasDensity ? [out.d0, out.d1, out.d2] : nil
        return WireReadout(text: formatReadout(out),
                           rgb: [Float(out.r), Float(out.g), Float(out.b)],
                           density: density)
    }

}

// MARK: Private reply/request shapes (src/ffi/preview.rs, tools.rs, dispatch.rs)

struct SessionSnapshotStamp: Equatable, Sendable {
    var revision: UInt64
    var previewEpoch: UInt64
}

struct UpdatePreviewRequest: Encodable {
    var index: Int
    var dragging: Bool
    var cropping: Bool
    var before: Bool
    var split: Bool
    var clip_shadows: Bool
    var clip_highlights: Bool
    var gpu: Bool
    var override_settings: WireSettings?
}

struct PreviewEditAction: Encodable {
    var kind = "preview_edit"
    var index: Int
    var settings: WireSettings
}

struct ExportPreviewNameReply: Decodable {
    var file_name: String
    var output_dir: String
}

struct DetectCropReply: Decodable {
    var crop: [Float]
    var straighten: Float
}

struct HealPlaceReply: Decodable {
    var index: Int
    var selected: Int
}

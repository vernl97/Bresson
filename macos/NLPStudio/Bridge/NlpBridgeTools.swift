import Foundation
import NlpStudioFFI

extension NlpBridge {
    // MARK: Tools

    @discardableResult
    func pickWb(index: Int, u: Float, v: Float) -> Bool {
        guard let handle else { return false }
        return nlp_pick_wb(handle, index, u, v)
    }

    @discardableResult
    func pickFilmBase(index: Int, u: Float, v: Float) -> Bool {
        guard let handle else { return false }
        return nlp_pick_film_base(handle, index, u, v)
    }

    func detectCrop(index: Int) -> (crop: [Float], straighten: Float)? {
        guard let handle else { return nil }
        guard let reply = decode(DetectCropReply.self, from: takeString(nlp_detect_crop_json(handle, index))) else { return nil }
        return (reply.crop, reply.straighten)
    }

    func cropFitAspect(insets: [Float], rotation: UInt8, aspect: String, swapped: Bool) -> [Float]? {
        guard let handle, let json = encode(insets) else { return nil }
        let text = json.withCString { insetsPtr in
            aspect.withCString { aspectPtr in
                nlp_crop_fit_aspect_json(handle, insetsPtr, rotation, aspectPtr, swapped)
            }
        }
        return decode([Float].self, from: takeString(text))
    }

    func healPlaceSpot(index: Int, points: [[Float]], rect: [Float],
                       radius: Float, opacity: Float, mode: String) -> (index: Int, selected: Int)? {
        guard let handle else { return nil }
        let req: [String: Any] = ["points": points, "rect": rect, "radius": radius,
                                  "opacity": opacity, "mode": mode]
        guard let data = try? JSONSerialization.data(withJSONObject: req),
              let json = String(data: data, encoding: .utf8) else { return nil }
        let text = json.withCString { nlp_heal_place_spot_json(handle, index, $0) }
        guard let reply = decode(HealPlaceReply.self, from: takeString(text)) else { return nil }
        return (reply.index, reply.selected)
    }

    func canvasToUV(index: Int, rect: CGRect, point: CGPoint) -> [Float]? {
        guard let handle else { return nil }
        var u: Float = 0, v: Float = 0
        guard nlp_canvas_to_uv(handle, index, Float(rect.minX), Float(rect.minY),
                               Float(rect.width), Float(rect.height),
                               Float(point.x), Float(point.y), &u, &v) else { return nil }
        return [u, v]
    }

    func canvasToScreen(index: Int, rect: CGRect, uv: [Float]) -> CGPoint? {
        guard let handle, uv.count >= 2 else { return nil }
        var x: Float = 0, y: Float = 0
        guard nlp_canvas_to_screen(handle, index, Float(rect.minX), Float(rect.minY),
                                   Float(rect.width), Float(rect.height),
                                   uv[0], uv[1], &x, &y) else { return nil }
        return CGPoint(x: CGFloat(x), y: CGFloat(y))
    }

    func visualizeSpotsImage(level: Float) -> MetalRgbaOverlayInput? {
        guard let handle else { return nil }
        var out = NlpRgbaImageView()
        guard nlp_get_visualize_spots_image(handle, level, &out) else { return nil }
        return leasedRgbaInput(out.id)
    }

    func visualizeSpotsId(level: Float) -> UInt64 {
        guard let handle else { return 0 }
        return nlp_visualize_spots_id(handle, level)
    }

    func burnOverlayImage() -> MetalRgbaOverlayInput? {
        guard let handle else { return nil }
        var out = NlpRgbaImageView()
        guard nlp_get_burn_overlay_image(handle, &out) else { return nil }
        return leasedRgbaInput(out.id)
    }

    func burnOverlayId() -> UInt64 {
        guard let handle else { return 0 }
        return nlp_burn_overlay_id(handle)
    }

    @discardableResult
    func writeSynthNegative(path: String, ev: Double) -> Bool {
        path.withCString { nlp_write_synth_negative($0, ev) }
    }

    func leasedRgbaInput(_ id: UInt64) -> MetalRgbaOverlayInput? {
        guard let handle else { return nil }
        var out = NlpRgbaImageView()
        guard let lease = nlp_acquire_image_rgba(handle, id, &out) else { return nil }
        guard let ptr = out.ptr, out.width > 0, out.height > 0 else {
            nlp_lease_free(lease)
            return nil
        }
        let count = min(Int(out.len), Int(out.width) * Int(out.height) * 4)
        guard count > 0 else { nlp_lease_free(lease); return nil }
        let texels = MetalTexelBuffer<UInt8>(pointer: UnsafeRawPointer(ptr), count: count,
                                             release: { nlp_lease_free(lease) })
        return MetalRgbaOverlayInput(id: out.id, width: out.width, height: out.height, texels: texels)
    }
}

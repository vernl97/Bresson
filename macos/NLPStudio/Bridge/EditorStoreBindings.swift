import Foundation

// Slider/picker-facing writable properties on `EditorStore`. Kept in one
// file so views can bind with `$store.x` instead of building closure
// `Binding`s in `body`; the `Float`/`Double` and `UInt8` conversions live
// here rather than in each card.

extension EditorStore {
    // MARK: Basic tone

    var printExposure: Double {
        get { Double(settings.print_exposure) }
        set { previewSettings { $0.print_exposure = Float(newValue) } }
    }

    var brightness: Double {
        get { Double(settings.brightness) }
        set { previewSettings { $0.brightness = Float(newValue) } }
    }

    var contrast: Double {
        get { Double(settings.contrast) }
        set { previewSettings { $0.contrast = Float(newValue) } }
    }

    var highlights: Double {
        get { Double(settings.highlights) }
        set { previewSettings { $0.highlights = Float(newValue) } }
    }

    var shadows: Double {
        get { Double(settings.shadows) }
        set { previewSettings { $0.shadows = Float(newValue) } }
    }

    var whites: Double {
        get { Double(settings.whites) }
        set { previewSettings { $0.whites = Float(newValue) } }
    }

    var blacks: Double {
        get { Double(settings.blacks) }
        set { previewSettings { $0.blacks = Float(newValue) } }
    }

    // MARK: Colour balance & look

    var lut: String {
        get { settings.lut }
        set { commitSettings { $0.lut = newValue } }
    }

    var lutStrength: Double {
        get { Double(settings.lut_strength) }
        set { previewSettings { $0.lut_strength = Float(newValue) } }
    }

    var postSaturation: Double {
        get { Double(settings.post_saturation) }
        set { previewSettings { $0.post_saturation = UInt8(min(max(newValue.rounded(), 1), 10)) } }
    }

    var midCyan: Double {
        get { Double(settings.mid_cyan) }
        set { previewSettings { $0.mid_cyan = Float(newValue) } }
    }

    var midTint: Double {
        get { Double(settings.mid_tint) }
        set { previewSettings { $0.mid_tint = Float(newValue) } }
    }

    var midTemp: Double {
        get { Double(settings.mid_temp) }
        set { previewSettings { $0.mid_temp = Float(newValue) } }
    }

    var highCyan: Double {
        get { Double(settings.high_cyan) }
        set { previewSettings { $0.high_cyan = Float(newValue) } }
    }

    var highTint: Double {
        get { Double(settings.high_tint) }
        set { previewSettings { $0.high_tint = Float(newValue) } }
    }

    var highTemp: Double {
        get { Double(settings.high_temp) }
        set { previewSettings { $0.high_temp = Float(newValue) } }
    }

    var shadowCyan: Double {
        get { Double(settings.shadow_cyan) }
        set { previewSettings { $0.shadow_cyan = Float(newValue) } }
    }

    var shadowTint: Double {
        get { Double(settings.shadow_tint) }
        set { previewSettings { $0.shadow_tint = Float(newValue) } }
    }

    var shadowTemp: Double {
        get { Double(settings.shadow_temp) }
        set { previewSettings { $0.shadow_temp = Float(newValue) } }
    }

    var highRange: Double {
        get { Double(settings.high_range) }
        set { previewSettings { $0.high_range = Float(newValue) } }
    }

    var shadowRange: Double {
        get { Double(settings.shadow_range) }
        set { previewSettings { $0.shadow_range = Float(newValue) } }
    }

    // MARK: Finishing

    var glow: Double {
        get { Double(settings.glow) }
        set { previewSettings { $0.glow = Float(newValue) } }
    }

    var fade: Double {
        get { Double(settings.fade) }
        set { previewSettings { $0.fade = Float(newValue) } }
    }

    var chromaDenoise: Double {
        get { Double(settings.chroma_denoise) }
        set { previewSettings { $0.chroma_denoise = Float(newValue) } }
    }

    // MARK: Tone profile

    var toneProfile: String {
        get { settings.tone_profile }
        set { commitSettings { $0.tone_profile = newValue } }
    }

    // MARK: White balance

    var wbMode: String {
        get { settings.wb_mode }
        set { commitSettings { $0.wb_mode = newValue } }
    }

    var wbTempValue: Double {
        get { Double(settings.wb_temp) }
        set {
            previewSettings {
                $0.wb_temp = Float(newValue)
                $0.wb_mode = "Custom"
            }
        }
    }

    var wbTintScaled: Double {
        get { Double(settings.wb_tint) * 3 }
        set {
            previewSettings {
                $0.wb_tint = Float(newValue / 3)
                $0.wb_mode = "Custom"
            }
        }
    }

    // MARK: Crop

    var cropAngleDegrees: Double {
        get { Double(cropState.angle) }
        set { cropState.angle = Float(newValue) }
    }

    var cropWidthPixels: Int {
        get { cropPixels.width }
        set { setCropWidth(newValue) }
    }

    var cropHeightPixels: Int {
        get { cropPixels.height }
        set { setCropHeight(newValue) }
    }

    /// Full-resolution size of the frame after its quarter turns, then
    /// straighten — mirrors Rust `straightened_size`.
    var straightenedPixelSize: (width: Int, height: Int)? {
        guard let full = fullSize, full.count >= 2 else { return nil }
        let swapped = cropState.rotation % 2 == 1
        let w = Double(swapped ? full[1] : full[0])
        let h = Double(swapped ? full[0] : full[1])
        let degrees = Double(abs(cropState.angle))
        guard degrees >= 0.01, w >= 2, h >= 2 else { return (Int(w), Int(h)) }
        let a = degrees * .pi / 180
        let c = cos(a), s = sin(a)
        let scale = min(h / (h * c + w * s), w / (w * c + h * s))
        return (max(Int(w * scale), 1), max(Int(h * scale), 1))
    }

    /// Pending crop size in pixels, as the engine will render it.
    var cropPixels: (width: Int, height: Int) {
        guard let size = straightenedPixelSize else { return (0, 0) }
        let ins = cropState.insets
        guard ins.count == 4 else { return (size.width, size.height) }
        func inset(_ v: Float, _ full: Int) -> Int {
            Int((min(max(v, 0), 45) / 100) * Float(full))
        }
        let width = size.width - inset(ins[0], size.width) - inset(ins[2], size.width)
        let height = size.height - inset(ins[1], size.height) - inset(ins[3], size.height)
        return (max(width, 1), max(height, 1))
    }

    func setCropWidth(_ pixels: Int) {
        guard let width = straightenedPixelSize?.width, width > 0 else { return }
        let fraction = min(max(Double(pixels) / Double(width) * 100, 10), 100)
        var ins = cropState.insets
        guard ins.count == 4 else { return }
        let center = (Double(ins[0]) + 100 - Double(ins[2])) / 2
        let left = min(max(center - fraction / 2, 0), 100 - fraction)
        ins[0] = Float(left)
        ins[2] = Float(100 - fraction - left)
        cropState.insets = ins
        cropEdited()
    }

    func setCropHeight(_ pixels: Int) {
        guard let height = straightenedPixelSize?.height, height > 0 else { return }
        let fraction = min(max(Double(pixels) / Double(height) * 100, 10), 100)
        var ins = cropState.insets
        guard ins.count == 4 else { return }
        let center = (Double(ins[1]) + 100 - Double(ins[3])) / 2
        let top = min(max(center - fraction / 2, 0), 100 - fraction)
        ins[1] = Float(top)
        ins[3] = Float(100 - fraction - top)
        cropState.insets = ins
        cropEdited()
    }

    private func cropEdited() {
        cropState.aspect = "Free"
        refreshPreviewIfNeeded(force: false)
    }
}

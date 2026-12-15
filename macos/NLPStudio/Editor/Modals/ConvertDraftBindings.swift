import Foundation

// Draft-facing writable properties used by the convert/export sheets so
// views bind with `$draft.x` instead of closure `Binding`s in body.

extension WireConvertDialog {
    /// Changing the scan source also resets the film base (egui behaviour).
    var scanSource: String {
        get { settings.source }
        set {
            settings.source = newValue
            settings.film_base = (newValue == "TifScan" || newValue == "LinearScan") ? "Off" : "Auto"
        }
    }
}

extension WireSettings {
    /// `crosstalk_strength` is a `Float`; the slider is `Double`.
    var crosstalkStrengthPercent: Double {
        get { Double(crosstalk_strength) }
        set { crosstalk_strength = Float(newValue) }
    }
}

extension WireExportSettings {
    var jpegQualityValue: Double {
        get { Double(jpeg_quality) }
        set { jpeg_quality = UInt8(min(max(newValue.rounded(), 1), 100)) }
    }

    var longEdgeValue: Int {
        get { Int(long_edge) }
        set { long_edge = UInt32(max(0, newValue)) }
    }
}

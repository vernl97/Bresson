import AppKit
import SwiftUI

// Shared fixtures for Xcode SwiftUI previews. Previews never start the Rust
// session: `EditorStore(preview: true)` wraps an inert `NlpBridge`, and these
// fixtures inject realistic wire snapshots, presets, and generated sample
// images so every screen renders deterministically and cheaply.

@MainActor
enum PreviewFixtures {
    // MARK: - Wire data

    static var presets: WirePresetsCatalog {
        var c = WirePresetsCatalog()
        c.tone_profiles = [
            .init(value: "Standard", label: "Print - Standard"),
            .init(value: "AllSoft", label: "Print - Soft"),
            .init(value: "AllHard", label: "Print - Hard"),
            .init(value: "Logarithmic", label: "Cinematic - Log"),
            .init(value: "Linear", label: "Linear"),
        ]
        c.wb_modes = [
            .init(value: "AutoNeutral", label: "Auto Neutral"),
            .init(value: "AutoWarm", label: "Auto Warm"),
            .init(value: "AutoCool", label: "Auto Cool"),
            .init(value: "Standard", label: "Standard"),
            .init(value: "Kodak", label: "Kodak"),
            .init(value: "Fuji", label: "Fuji"),
            .init(value: "Custom", label: "Custom"),
        ]
        c.luts = [
            .init(value: "Frontier", label: "Frontier"),
            .init(value: "Natural", label: "Natural"),
            .init(value: "Kodak Portra 400", label: "Kodak Portra 400"),
            .init(value: "Kodak Gold 200", label: "Kodak Gold 200"),
            .init(value: "Fuji Pro 400H", label: "Fuji Pro 400H"),
        ]
        c.color_models = [
            .init(value: "Basic", label: "Basic"),
            .init(value: "Frontier", label: "Frontier"),
            .init(value: "Noritsu", label: "Noritsu"),
            .init(value: "BlackAndWhite", label: "B+W"),
            .init(value: "None", label: "None"),
        ]
        c.sources = [
            .init(value: "DigitalCamera", label: "Digital Camera"),
            .init(value: "VueScanRaw", label: "VueScan / SilverFast DNG"),
            .init(value: "TifScan", label: "TIF Scan"),
            .init(value: "LinearScan", label: "Linear Scan"),
        ]
        c.image_types = [
            .init(value: "Negative", label: "Negative (C-41 / B&W)"),
            .init(value: "Positive", label: "Positive (Slide)"),
            .init(value: "EditOnly", label: "Edit Only"),
        ]
        c.film_bases = [
            .init(value: "Auto", label: "Auto (brightest area)"),
            .init(value: "Sampled", label: "Sampled border"),
            .init(value: "AsShot", label: "As shot"),
            .init(value: "Off", label: "Off"),
        ]
        c.roll_modes = [
            .init(value: "Lab", label: "Lab (per frame)"),
            .init(value: "Darkroom", label: "Darkroom (one setting)"),
        ]
        c.crop_aspects = [
            .init(value: "Original", label: "Original"),
            .init(value: "Free", label: "Free"),
            .init(value: "3:2", label: "3:2"),
            .init(value: "4:5", label: "4:5"),
            .init(value: "1:1", label: "1:1"),
            .init(value: "16:9", label: "16:9"),
        ]
        c.export_formats = [
            .init(value: "Jpeg", label: "JPEG"),
            .init(value: "Tiff", label: "TIFF"),
            .init(value: "Png", label: "PNG"),
        ]
        c.output_spaces = [
            .init(value: "Srgb", label: "sRGB"),
            .init(value: "DisplayP3", label: "Display P3"),
            .init(value: "AdobeRgb", label: "Adobe RGB"),
        ]
        c.placements = [
            .init(value: "Subfolder", label: "Subfolder"),
            .init(value: "Beside", label: "Beside original"),
        ]
        c.sharpenings = [
            .init(value: "LeaveAsSet", label: "Leave As Set"),
            .init(value: "Off", label: "Off"),
            .init(value: "On", label: "On"),
        ]
        c.crosstalk_profiles = [
            .init(value: "Generic", label: "Generic"),
            .init(value: "KodakPortra", label: "Kodak Portra"),
            .init(value: "FujiPro", label: "Fuji Pro"),
        ]
        c.film_stocks = [
            .init(value: "Fujicolor C200"),
            .init(value: "Kodak Gold 200"),
            .init(value: "Kodak Ektar 100"),
        ]
        c.builtin_export_presets = [
            exportPreset("JPEG — Full Size", format: "Jpeg", sixteenBit: false),
            exportPreset("TIFF 16-bit", format: "Tiff", sixteenBit: true),
            exportPreset("Web JPEG", format: "Jpeg", sixteenBit: false, longEdge: 2048),
        ]
        return c
    }

    private static func exportPreset(
        _ name: String, format: String, sixteenBit: Bool, longEdge: UInt32 = 0
    ) -> WireExportPreset {
        var preset = WireExportPreset()
        preset.name = name
        preset.export = sampleExport
        preset.export.format = format
        preset.export.sixteen_bit = sixteenBit
        preset.export.long_edge = longEdge
        return preset
    }

    static var sampleExport: WireExportSettings {
        var e = WireExportSettings()
        e.format = "Tiff"
        e.sixteen_bit = true
        e.zip_compression = true
        e.jpeg_quality = 95
        e.space = "Srgb"
        e.placement = "Subfolder"
        e.subfolder = "Positives"
        e.suffix = "-positive"
        e.name_template = "{name}{suffix}"
        e.long_edge = 0
        e.sharpening = "LeaveAsSet"
        e.hdr = false
        return e
    }

    static var sampleMetadata: WireFilmMetadata {
        var m = WireFilmMetadata()
        m.camera_make = "Nikon"
        m.camera_model = "FM2"
        m.lens = "50mm f/1.8"
        m.film_stock = "Kodak Portra 400"
        m.film_iso = "400"
        m.shot_at_iso = "400"
        m.shutter_speed = "1/125"
        m.aperture = "f/8"
        m.developer = "C-41"
        m.development_notes = "Lab developed, noritsu"
        return m
    }

    static var sampleSettings: WireSettings {
        var s = WireSettings()
        s.source = "TifScan"
        s.image_type = "Negative"
        s.color_model = "Basic"
        s.film_base = "Auto"
        s.tone_profile = "Standard"
        s.print_exposure = 0.15
        s.brightness = 4
        s.contrast = 8
        s.highlights = -10
        s.shadows = 12
        s.whites = 3
        s.blacks = -4
        s.wb_mode = "AutoNeutral"
        s.wb_temp = 4
        s.wb_tint = -2
        s.mid_cyan = 2
        s.mid_tint = 3
        s.mid_temp = 4
        s.lut = "Frontier"
        s.lut_strength = 85
        s.post_saturation = 5
        s.use_roll = false
        s.roll_mode = "Lab"
        var spot = WireHealSpot()
        spot.at = [0.42, 0.55]
        spot.from = [0.49, 0.55]
        spot.radius = 0.018
        spot.mode = "Heal"
        spot.opacity = 100
        s.heal = [spot]
        var stroke = WireBurnStroke()
        stroke.points = [[0.28, 0.62], [0.36, 0.58], [0.45, 0.55]]
        stroke.radius = 0.08
        stroke.feather = 50
        stroke.flow = 60
        stroke.ev = 0.5
        s.burn = [stroke]
        return s
    }

    static var sampleHistogram: [[UInt32]] {
        (0..<3).map { channel in
            let center = [0.34, 0.44, 0.52][channel]
            return (0..<256).map { i in
                let x = Double(i) / 255
                let bell = exp(-pow((x - center) / 0.18, 2)) * 8200
                let shadow = exp(-pow((x - 0.07) / 0.06, 2)) * (channel == 2 ? 4600 : 1400)
                let highlight = exp(-pow((x - 0.9) / 0.08, 2)) * (channel == 0 ? 1800 : 900)
                return UInt32(max(0, bell + shadow + highlight))
            }
        }
    }

    static var sampleCurves: [[Float]] {
        stride(from: 0.0, through: 1.0, by: 1.0 / 32.0).map { x in
            let s = x * x * (3 - 2 * x)
            return [
                Float(x),
                Float(min(1, max(0, s + 0.04))),
                Float(s),
                Float(min(1, max(0, s - 0.05))),
            ]
        }
    }

}

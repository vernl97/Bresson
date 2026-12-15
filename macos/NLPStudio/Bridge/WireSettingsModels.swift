import Foundation

/// Rust `FilmMetadata` (src/engine/settings/film.rs).
struct WireFilmMetadata: Codable, Equatable, Sendable {
    var camera_make: String = ""
    var camera_model: String = ""
    var lens: String = ""
    var film_stock: String = ""
    var film_iso: String = ""
    var shot_at_iso: String = ""
    var shutter_speed: String = ""
    var aperture: String = ""
    var developer: String = ""
    var development_notes: String = ""
}

extension WireFilmMetadata {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        camera_make = try c.decodeIfPresent(String.self, forKey: .camera_make) ?? d.camera_make
        camera_model = try c.decodeIfPresent(String.self, forKey: .camera_model) ?? d.camera_model
        lens = try c.decodeIfPresent(String.self, forKey: .lens) ?? d.lens
        film_stock = try c.decodeIfPresent(String.self, forKey: .film_stock) ?? d.film_stock
        film_iso = try c.decodeIfPresent(String.self, forKey: .film_iso) ?? d.film_iso
        shot_at_iso = try c.decodeIfPresent(String.self, forKey: .shot_at_iso) ?? d.shot_at_iso
        shutter_speed = try c.decodeIfPresent(String.self, forKey: .shutter_speed) ?? d.shutter_speed
        aperture = try c.decodeIfPresent(String.self, forKey: .aperture) ?? d.aperture
        developer = try c.decodeIfPresent(String.self, forKey: .developer) ?? d.developer
        development_notes = try c.decodeIfPresent(String.self, forKey: .development_notes) ?? d.development_notes
    }

    enum CodingKeys: String, CodingKey {
        case camera_make, camera_model, lens, film_stock, film_iso, shot_at_iso
        case shutter_speed, aperture, developer, development_notes
    }
}

/// Rust `ExportSettings` (src/engine/settings/export.rs), `#[serde(default)]`.
struct WireExportSettings: Codable, Equatable, Sendable {
    var format: String = "Jpeg"
    var sixteen_bit: Bool = true
    var zip_compression: Bool = true
    var jpeg_quality: UInt8 = 95
    var space: String = "Srgb"
    var placement: String = "Subfolder"
    var subfolder: String = "Positives"
    var suffix: String = "-positive"
    var name_template: String = "{name}{suffix}"
    var long_edge: UInt32 = 0
    var output_dir: String? = nil
    var sharpening: String = "LeaveAsSet"
    var hdr: Bool = false
}

extension WireExportSettings {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        format = try c.decodeIfPresent(String.self, forKey: .format) ?? d.format
        sixteen_bit = try c.decodeIfPresent(Bool.self, forKey: .sixteen_bit) ?? d.sixteen_bit
        zip_compression = try c.decodeIfPresent(Bool.self, forKey: .zip_compression) ?? d.zip_compression
        jpeg_quality = try c.decodeIfPresent(UInt8.self, forKey: .jpeg_quality) ?? d.jpeg_quality
        space = try c.decodeIfPresent(String.self, forKey: .space) ?? d.space
        placement = try c.decodeIfPresent(String.self, forKey: .placement) ?? d.placement
        subfolder = try c.decodeIfPresent(String.self, forKey: .subfolder) ?? d.subfolder
        suffix = try c.decodeIfPresent(String.self, forKey: .suffix) ?? d.suffix
        name_template = try c.decodeIfPresent(String.self, forKey: .name_template) ?? d.name_template
        long_edge = try c.decodeIfPresent(UInt32.self, forKey: .long_edge) ?? d.long_edge
        output_dir = try c.decodeIfPresent(String.self, forKey: .output_dir)
        sharpening = try c.decodeIfPresent(String.self, forKey: .sharpening) ?? d.sharpening
        hdr = try c.decodeIfPresent(Bool.self, forKey: .hdr) ?? d.hdr
    }
}

/// Rust `ExportPreset` (`name` + `export`).
struct WireExportPreset: Codable, Equatable, Sendable {
    var name: String = ""
    var export: WireExportSettings = WireExportSettings()
}

/// Rust `ConvertDialog`.
struct WireConvertDialog: Codable, Equatable, Sendable {
    var targets: [Int] = []
    var as_roll: Bool = false
    var settings: WireSettings = WireSettings()
}

/// Rust `ExposurePromptSummary`.
struct WireExposurePrompt: Codable, Equatable, Sendable {
    var count: Int = 0
    var spread: Double = 0
}

/// Rust sidecar `Flag`; serde sends variant names ("None"/"Pick"/"Reject").
enum WireFlag: String, Codable, Equatable, Sendable {
    case none = "None"
    case pick = "Pick"
    case reject = "Reject"

    init(from decoder: Decoder) throws {
        let raw = try String(from: decoder)
        switch raw.lowercased() {
        case "pick": self = .pick
        case "reject", "rejected": self = .reject
        default: self = .none
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(rawValue)
    }
}

/// Rust `ProxyKind` (snapshot.rs): tagged by `kind`, `message` only on
/// failure. The tile treats any non-`failed` kind as still loading.
struct WireProxyKind: Codable, Equatable, Sendable {
    var kind: String = "not_loaded"
    var message: String? = nil
}

extension WireProxyKind {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        kind = try c.decodeIfPresent(String.self, forKey: .kind) ?? d.kind
        message = try c.decodeIfPresent(String.self, forKey: .message)
    }
}

/// Rust `FrameSummary` (snapshot.rs). `proxy`/`auto` are the extra roll
/// fields the grid renders alongside `thumb_id`/`converted`.
struct WireFrameSummary: Codable, Equatable, Identifiable, Sendable {
    var path: String = ""
    var name: String = ""
    var flag: WireFlag = .none
    var settings: WireSettings = WireSettings()
    var metadata: WireFilmMetadata = WireFilmMetadata()
    var converted: Bool = false
    var is_roll: Bool = false
    var proxy: WireProxyKind = WireProxyKind()
    var exporting: Bool = false
    var auto: String = "off"
    var convert_pending: Bool = false
    var dirty: Bool = false
    var thumb_id: UInt64? = nil
    var thumb_neg_id: UInt64? = nil
    var id: String { path }
}

/// Rust `SectionState`; `section` is the snake_case `EditSection` name.
struct WireSectionState: Codable, Equatable, Sendable {
    var section: String = ""
    var title: String = ""
    var modified: Bool = false
}

/// Rust `Toast`.
struct WireToast: Codable, Equatable, Sendable {
    var text: String = ""
    var until: Double = 0
    var error: Bool = false
    var reveal: String? = nil

    var expiresAt: Date? {
        until > 0 ? Date(timeIntervalSinceReferenceDate: until) : nil
    }

    /// Identity including the deadline so a re-posted toast refreshes.
    var toastKey: String {
        "\(text)\u{1F}\(error ? 1 : 0)\u{1F}\(until)\u{1F}\(reveal ?? "")"
    }
}

/// Rust `DefaultsSummary`.
struct WireDefaultsSummary: Codable, Equatable, Sendable {
    var settings: WireSettings = WireSettings()
    var export: WireExportSettings = WireExportSettings()
    var presets: [WireExportPreset] = []
    var last_folder: String? = nil
}

/// Rust `RollInfo` (sidecar/defaults.rs); every field optional on the wire.
struct WireRollInfo: Codable, Equatable, Sendable {
    var name: String = ""
    var date: String = ""
    var metadata: WireFilmMetadata = WireFilmMetadata()
    var notes: String = ""
    var created: UInt64 = 0
    var export_dir: String? = nil
}

extension WireRollInfo {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? d.name
        date = try c.decodeIfPresent(String.self, forKey: .date) ?? d.date
        metadata = try c.decodeIfPresent(WireFilmMetadata.self, forKey: .metadata) ?? d.metadata
        notes = try c.decodeIfPresent(String.self, forKey: .notes) ?? d.notes
        created = try c.decodeIfPresent(UInt64.self, forKey: .created) ?? d.created
        export_dir = try c.decodeIfPresent(String.self, forKey: .export_dir)
    }
}

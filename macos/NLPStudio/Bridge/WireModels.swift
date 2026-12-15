import Foundation

// Codable mirrors of the Rust wire types (src/engine/settings/*,
// src/session/snapshot.rs, src/ffi/dispatch.rs + preview.rs).
// Property names are the snake_case JSON keys, as siblings consume them
// (`settings.tone_profile`, `frame.thumb_id`, `presets.tone_profiles`).

/// Rust `Settings` (src/engine/settings/mod.rs), `#[serde(default)]`.
struct WireSettings: Codable, Equatable, Sendable {
    var source: String = "DigitalCamera"
    var image_type: String = "Negative"
    var color_model: String = "Basic"
    var crosstalk: String = ""
    var crosstalk_strength: Float = 100
    var film_base: String = "Auto"
    var film_base_sample: [Float] = [1, 1, 1]
    var auto_crop: Bool = false
    var flat_field: String? = nil
    var rotation: UInt8 = 0
    var flip_h: Bool = false
    var straighten: Float = 0
    var crop: [Float] = [0, 0, 0, 0]
    var crop_aspect: String = "Original"
    var tone_profile: String = "Standard"
    var print_exposure: Float = 0
    var brightness: Float = 0
    var contrast: Float = 0
    var highlights: Float = 0
    var shadows: Float = 0
    var whites: Float = 0
    var blacks: Float = 0
    var glow: Float = 0
    var fade: Float = 0
    var chroma_denoise: Float = 25
    var wb_mode: String = "AutoNeutral"
    var wb_temp: Float = 0
    var wb_tint: Float = 0
    var filtration: [Float] = [0, 0, 0]
    var master_cyan: Float = 0
    var master_tint: Float = 0
    var master_temp: Float = 0
    var master_sat: Float = 0
    var mid_cyan: Float = 0
    var mid_tint: Float = 0
    var mid_temp: Float = 0
    var mid_sat: Float = 0
    var high_cyan: Float = 0
    var high_tint: Float = 0
    var high_temp: Float = 0
    var high_sat: Float = 0
    var high_range: Float = 5
    var shadow_cyan: Float = 0
    var shadow_tint: Float = 0
    var shadow_temp: Float = 0
    var shadow_sat: Float = 0
    var shadow_range: Float = 5
    var lut: String = "Frontier"
    var lut_strength: Float = 100
    var post_saturation: UInt8 = 5
    var sharpening: String = "LeaveAsSet"
    var use_roll: Bool = false
    var roll_mode: String = "Lab"
    var heal: [WireHealSpot] = []
    var burn: [WireBurnStroke] = []

    static let defaultSettings = WireSettings()

    enum CodingKeys: String, CodingKey {
        case source, image_type, color_model, crosstalk, crosstalk_strength, film_base
        case film_base_sample, auto_crop, flat_field, rotation, flip_h, straighten, crop
        case crop_aspect, tone_profile, print_exposure, brightness, contrast, highlights
        case shadows, whites, blacks, glow, fade, chroma_denoise, wb_mode, wb_temp, wb_tint
        case filtration, master_cyan, master_tint, master_temp, master_sat
        case mid_cyan, mid_tint, mid_temp, mid_sat, high_cyan, high_tint, high_temp
        case high_sat, high_range, shadow_cyan, shadow_tint, shadow_temp, shadow_sat
        case shadow_range, lut
        case lut_strength, post_saturation, sharpening, use_roll, roll_mode, heal, burn
    }
}

extension WireSettings {
    /// Every field falls back to its Rust default; `heal`/`burn` are
    /// omitted by serde when empty, so they decode as `[]`.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self.defaultSettings
        source = try c.decodeIfPresent(String.self, forKey: .source) ?? d.source
        image_type = try c.decodeIfPresent(String.self, forKey: .image_type) ?? d.image_type
        color_model = try c.decodeIfPresent(String.self, forKey: .color_model) ?? d.color_model
        crosstalk = try c.decodeIfPresent(String.self, forKey: .crosstalk) ?? d.crosstalk
        crosstalk_strength = try c.decodeIfPresent(Float.self, forKey: .crosstalk_strength) ?? d.crosstalk_strength
        film_base = try c.decodeIfPresent(String.self, forKey: .film_base) ?? d.film_base
        film_base_sample = try c.decodeIfPresent([Float].self, forKey: .film_base_sample) ?? d.film_base_sample
        auto_crop = try c.decodeIfPresent(Bool.self, forKey: .auto_crop) ?? d.auto_crop
        flat_field = try c.decodeIfPresent(String.self, forKey: .flat_field)
        rotation = try c.decodeIfPresent(UInt8.self, forKey: .rotation) ?? d.rotation
        flip_h = try c.decodeIfPresent(Bool.self, forKey: .flip_h) ?? d.flip_h
        straighten = try c.decodeIfPresent(Float.self, forKey: .straighten) ?? d.straighten
        crop = try c.decodeIfPresent([Float].self, forKey: .crop) ?? d.crop
        crop_aspect = try c.decodeIfPresent(String.self, forKey: .crop_aspect) ?? d.crop_aspect
        tone_profile = try c.decodeIfPresent(String.self, forKey: .tone_profile) ?? d.tone_profile
        print_exposure = try c.decodeIfPresent(Float.self, forKey: .print_exposure) ?? d.print_exposure
        brightness = try c.decodeIfPresent(Float.self, forKey: .brightness) ?? d.brightness
        contrast = try c.decodeIfPresent(Float.self, forKey: .contrast) ?? d.contrast
        highlights = try c.decodeIfPresent(Float.self, forKey: .highlights) ?? d.highlights
        shadows = try c.decodeIfPresent(Float.self, forKey: .shadows) ?? d.shadows
        whites = try c.decodeIfPresent(Float.self, forKey: .whites) ?? d.whites
        blacks = try c.decodeIfPresent(Float.self, forKey: .blacks) ?? d.blacks
        glow = try c.decodeIfPresent(Float.self, forKey: .glow) ?? d.glow
        fade = try c.decodeIfPresent(Float.self, forKey: .fade) ?? d.fade
        chroma_denoise = try c.decodeIfPresent(Float.self, forKey: .chroma_denoise) ?? d.chroma_denoise
        wb_mode = try c.decodeIfPresent(String.self, forKey: .wb_mode) ?? d.wb_mode
        wb_temp = try c.decodeIfPresent(Float.self, forKey: .wb_temp) ?? d.wb_temp
        wb_tint = try c.decodeIfPresent(Float.self, forKey: .wb_tint) ?? d.wb_tint
        filtration = try c.decodeIfPresent([Float].self, forKey: .filtration) ?? d.filtration
        master_cyan = try c.decodeIfPresent(Float.self, forKey: .master_cyan) ?? d.master_cyan
        master_tint = try c.decodeIfPresent(Float.self, forKey: .master_tint) ?? d.master_tint
        master_temp = try c.decodeIfPresent(Float.self, forKey: .master_temp) ?? d.master_temp
        master_sat = try c.decodeIfPresent(Float.self, forKey: .master_sat) ?? d.master_sat
        mid_cyan = try c.decodeIfPresent(Float.self, forKey: .mid_cyan) ?? d.mid_cyan
        mid_tint = try c.decodeIfPresent(Float.self, forKey: .mid_tint) ?? d.mid_tint
        mid_temp = try c.decodeIfPresent(Float.self, forKey: .mid_temp) ?? d.mid_temp
        mid_sat = try c.decodeIfPresent(Float.self, forKey: .mid_sat) ?? d.mid_sat
        high_cyan = try c.decodeIfPresent(Float.self, forKey: .high_cyan) ?? d.high_cyan
        high_tint = try c.decodeIfPresent(Float.self, forKey: .high_tint) ?? d.high_tint
        high_temp = try c.decodeIfPresent(Float.self, forKey: .high_temp) ?? d.high_temp
        high_sat = try c.decodeIfPresent(Float.self, forKey: .high_sat) ?? d.high_sat
        high_range = try c.decodeIfPresent(Float.self, forKey: .high_range) ?? d.high_range
        shadow_cyan = try c.decodeIfPresent(Float.self, forKey: .shadow_cyan) ?? d.shadow_cyan
        shadow_tint = try c.decodeIfPresent(Float.self, forKey: .shadow_tint) ?? d.shadow_tint
        shadow_temp = try c.decodeIfPresent(Float.self, forKey: .shadow_temp) ?? d.shadow_temp
        shadow_sat = try c.decodeIfPresent(Float.self, forKey: .shadow_sat) ?? d.shadow_sat
        shadow_range = try c.decodeIfPresent(Float.self, forKey: .shadow_range) ?? d.shadow_range
        lut = try c.decodeIfPresent(String.self, forKey: .lut) ?? d.lut
        lut_strength = try c.decodeIfPresent(Float.self, forKey: .lut_strength) ?? d.lut_strength
        post_saturation = try c.decodeIfPresent(UInt8.self, forKey: .post_saturation) ?? d.post_saturation
        sharpening = try c.decodeIfPresent(String.self, forKey: .sharpening) ?? d.sharpening
        use_roll = try c.decodeIfPresent(Bool.self, forKey: .use_roll) ?? d.use_roll
        roll_mode = try c.decodeIfPresent(String.self, forKey: .roll_mode) ?? d.roll_mode
        heal = try c.decodeIfPresent([WireHealSpot].self, forKey: .heal) ?? []
        burn = try c.decodeIfPresent([WireBurnStroke].self, forKey: .burn) ?? []
    }
}

/// Rust `HealSpot`; `path` omitted when empty.
struct WireHealSpot: Codable, Equatable, Sendable {
    var at: [Float] = [0.5, 0.5]
    var from: [Float] = [0.5, 0.5]
    var radius: Float = 0.006
    var mode: String = "Heal"
    var opacity: Float = 100
    var path: [[Float]] = []
}

extension WireHealSpot {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        at = try c.decodeIfPresent([Float].self, forKey: .at) ?? d.at
        from = try c.decodeIfPresent([Float].self, forKey: .from) ?? d.from
        radius = try c.decodeIfPresent(Float.self, forKey: .radius) ?? d.radius
        mode = try c.decodeIfPresent(String.self, forKey: .mode) ?? d.mode
        opacity = try c.decodeIfPresent(Float.self, forKey: .opacity) ?? d.opacity
        path = try c.decodeIfPresent([[Float]].self, forKey: .path) ?? []
    }
}

/// Rust `BurnStroke`.
struct WireBurnStroke: Codable, Equatable, Sendable {
    var points: [[Float]] = []
    var radius: Float = 0.03
    var feather: Float = 50
    var flow: Float = 50
    var ev: Float = 0.5
    var erase: Bool = false
}

extension WireBurnStroke {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        points = try c.decodeIfPresent([[Float]].self, forKey: .points) ?? d.points
        radius = try c.decodeIfPresent(Float.self, forKey: .radius) ?? d.radius
        feather = try c.decodeIfPresent(Float.self, forKey: .feather) ?? d.feather
        flow = try c.decodeIfPresent(Float.self, forKey: .flow) ?? d.flow
        ev = try c.decodeIfPresent(Float.self, forKey: .ev) ?? d.ev
        erase = try c.decodeIfPresent(Bool.self, forKey: .erase) ?? d.erase
    }
}

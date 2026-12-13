import Foundation

/// Editor tools (chrome rail); shortcuts mirror `src/app/editor/shortcuts.rs`
/// (Esc / W / C / Q / K).
enum EditorTool: String, CaseIterable, Identifiable, Sendable {
    case adjust, whiteBalance, crop, heal, burn

    var id: String { rawValue }

    var title: String {
        switch self {
        case .adjust: "Adjust"
        case .whiteBalance: "White Balance"
        case .crop: "Crop & Straighten"
        case .heal: "Spot Healing"
        case .burn: "Dodge & Burn"
        }
    }

    var symbol: String {
        switch self {
        case .adjust: "slider.horizontal.3"
        case .whiteBalance: "eyedropper"
        case .crop: "crop.rotate"
        case .heal: "bandage"
        case .burn: "paintbrush.pointed"
        }
    }

    var shortcut: String {
        switch self {
        case .adjust: "Esc"
        case .whiteBalance: "W"
        case .crop: "C"
        case .heal: "Q"
        case .burn: "K"
        }
    }
}

/// Colour toning tab (mids / highlights / shadows ranges).
enum ColorToneTab: String, CaseIterable, Sendable {
    case midtones = "Midtones", highlights = "Highlights", shadows = "Shadows"
}

/// When the crop's rule-of-thirds grid shows (Rust `CropGrid`).
enum CropGridMode: String, CaseIterable, Sendable {
    case always = "Always", auto = "Auto", never = "Never"
}

/// When heal spot circles show (Rust `ToolOverlay`).
enum HealOverlayMode: String, CaseIterable, Sendable {
    case always = "Always", auto = "Auto", selected = "Selected", never = "Never"
}

/// Dodge & burn brush mode (Rust `BurnMode`).
enum BurnBrushMode: String, CaseIterable, Sendable {
    case dodge = "Dodge", burn = "Burn", erase = "Erase"
}

/// Uncommitted crop state (Rust `CropEdit`): insets in percent [l, t, r, b],
/// `aspect` the `CropAspect` variant name, `lockedAspect` where the lock
/// returns from `Free`.
struct CropToolState: Equatable, Sendable {
    var insets: [Float] = [0, 0, 0, 0]
    var angle: Float = 0
    var aspect: String = "Original"
    var lockedAspect: String = "Original"
    var swapped: Bool = false
    var rotation: UInt8 = 0
    var flipH: Bool = false
    var levelArmed: Bool = false
    var gridMode: CropGridMode = .always
}

/// Spot-healing brush state (Rust `HealEdit`). `mode` is the `HealMode`
/// variant name ("Heal"/"Clone").
struct HealToolState: Equatable, Sendable {
    var mode: String = "Heal"
    var radius: Float = 0.006
    var opacity: Float = 100
    var selectedIndex: Int? = nil
    var overlayMode: HealOverlayMode = .always
    var visualizeSpots: Bool = false
    var visualizeLevel: Float = 0.5

    /// Rust bounds (`src/session/tools/heal.rs`).
    static let minRadius: Float = 0.0008
    static let maxRadius: Float = 0.08
    static let sizeStep: Float = 1.2

    /// Log-scale 1...100 slider value for `radius` (Rust `brush_size_of`).
    static func sizeOf(radius: Float) -> Float {
        let r = min(max(radius, minRadius), maxRadius)
        return Float(1 + 99 * log(Double(r / minRadius)) / log(Double(maxRadius / minRadius)))
    }

    /// Inverse of `sizeOf` (Rust `brush_radius_of`).
    static func radiusOf(size: Float) -> Float {
        minRadius * Float(exp(Double((size - 1) / 99) * log(Double(maxRadius / minRadius))))
    }
}

/// Heal/clone spot mode (Rust `HealMode`); `HealToolState.mode` carries
/// the raw variant name.
enum HealMode: String, CaseIterable, Sendable {
    case clone = "Clone", heal = "Heal"
}

/// Dodge & burn brush state (Rust `BurnEdit`); `pendingStroke` is the
/// stroke being painted, committed on release.
struct BurnToolState: Equatable, Sendable {
    var mode: BurnBrushMode = .dodge
    var ev: Float = 0.5
    var radius: Float = 0.03
    var feather: Float = 50
    var flow: Float = 50
    var showOverlay: Bool = false
    var pendingStroke: WireBurnStroke? = nil

    /// Rust bounds (`src/session/tools/burn.rs`).
    static let minRadius: Float = 0.004
    static let maxRadius: Float = 0.3
    static let sizeStep: Float = 1.2

    static func sizeOf(radius: Float) -> Float {
        let r = min(max(radius, minRadius), maxRadius)
        return Float(1 + 99 * log(Double(r / minRadius)) / log(Double(maxRadius / minRadius)))
    }

    static func radiusOf(size: Float) -> Float {
        minRadius * Float(exp(Double((size - 1) / 99) * log(Double(maxRadius / minRadius))))
    }

    /// Slider-facing alias for `ev` (stops at full coverage).
    var exposure: Double {
        get { Double(ev) }
        set { ev = Float(newValue) }
    }
}

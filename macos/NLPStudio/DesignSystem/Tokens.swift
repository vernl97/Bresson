import SwiftUI

// MARK: - Spacing

enum Spacing {
    static let xxs: CGFloat = 2
    static let xs: CGFloat = 4
    static let s: CGFloat = 8
    static let m: CGFloat = 12
    static let l: CGFloat = 16
    static let xl: CGFloat = 24
}

// MARK: - Radius

enum Radius {
    static let s: CGFloat = 6
    static let m: CGFloat = 8
    static let control: CGFloat = 10
    static let card: CGFloat = 12
    static let panel: CGFloat = 18
    static let pill: CGFloat = 999
}

// MARK: - Animation

enum EditorAnimation {
    static let controlSpring = Animation.snappy(duration: 0.24, extraBounce: 0.04)
    static let panelSpring = Animation.smooth(duration: 0.32)
    static let toastSpring = Animation.snappy(duration: 0.30, extraBounce: 0.06)
    /// Sidebar content swap on a tool change: a short crossfade, not a
    /// panel transition, so the change reads as quiet rather than a pop.
    static let inspectorSwap = Animation.smooth(duration: 0.18)
}

// MARK: - Metrics

enum EditorMetrics {
    static let inspectorWidth: CGFloat = 280
    static let inspectorMinWidth: CGFloat = 260
    static let inspectorMaxWidth: CGFloat = 352
    static let filmstripWidth: CGFloat = 152
    static let toolbarHeight: CGFloat = 48
    /// Height of the system Liquid Glass toolbar capsules (Back/Filmstrip,
    /// tool rail); custom pills opt out of the shared background and match it.
    static let toolbarPillHeight: CGFloat = 37

    // Pixelmator-accurate compact slider geometry
    static let sliderTrackHeight: CGFloat = 4
    static let thumbWidth: CGFloat = 9
    static let thumbHeight: CGFloat = 17
    static let unipolarThumbWidth: CGFloat = 18
    static let unipolarThumbHeight: CGFloat = 12
    static let thumbShadowRadius: CGFloat = 2.5
    static let thumbShadowYOffset: CGFloat = 1
    static let sliderHitHeight: CGFloat = 20
    static let sliderNotchWidth: CGFloat = 1
    static let sliderNotchHeight: CGFloat = 8
    static let sliderScrubPointsForFullRange: Double = 160

    static let hairlineWidth: CGFloat = 0.75
    static let modifiedDotDiameter: CGFloat = 5
    static let modifiedIndicatorFrame: CGFloat = 14

    static let controlHeight: CGFloat = 28
    static let cardHeaderHeight: CGFloat = 22
    static let documentTabHeight: CGFloat = 24
    static let pillButtonHeight: CGFloat = 30
    static let compactPillButtonHeight: CGFloat = 28
    static let zoomSliderWidth: CGFloat = 88
    static let valueReadoutWidth: CGFloat = 58
    static let valueFieldWidth: CGFloat = 64
    static let histogramHeight: CGFloat = 104

    // 3-way colour balance wheel (arcs + handle fit the 166 pt canvas)
    static let colorWheelDiameter: CGFloat = 124
    static let colorWheelArcRadius: CGFloat = 76
    static let colorWheelHandleDiameter: CGFloat = 14
    static let colorWheelCanvasSize: CGFloat = 166

    // Crisp macOS 26 toolbar & inspector sizing
    static let toolbarIconSize: CGFloat = 15
    static let panelIconSize: CGFloat = 14
    static let cardIconSize: CGFloat = 13
    static let toolButtonDiameter: CGFloat = 32
    static let compactToolButtonDiameter: CGFloat = 30
    static let iconButtonDiameter: CGFloat = 28
    static let cardIconButtonDiameter: CGFloat = 24

    static let emptyIconContainerDiameter: CGFloat = 56
    static let emptyIconSize: CGFloat = 28
    static let emptyStateMinHeight: CGFloat = 240
    static let loadingIndicatorSize: CGFloat = 28

    static let toastShadowRadius: CGFloat = 12
    static let toastShadowYOffset: CGFloat = 4
    static let toastGlassTintOpacity: Double = 0.22
    static let toastMaxWidth: CGFloat = 360

    static let disabledOpacity: Double = 0.45
    static let autoOpacity: Double = 1.0
    static let trackGradientOpacity: Double = 1.0
}

// MARK: - Color helpers

extension Color {
    init(hex: UInt32, opacity: Double = 1) {
        let red = Double((hex >> 16) & 0xFF) / 255.0
        let green = Double((hex >> 8) & 0xFF) / 255.0
        let blue = Double(hex & 0xFF) / 255.0
        self.init(red: red, green: green, blue: blue, opacity: opacity)
    }
}

// MARK: - EditorColor

enum EditorColor {
    // Studio surfaces sampled from Pixelmator Pro with Digital Color Meter:
    // canvas/window background #1E1E1E (0.118).
    // The top toolbar and floating panels keep the system Liquid Glass so
    // the gray behind them shows through.
    static let canvasHex: UInt32 = 0x1E1E1E
    static let canvas = Color(hex: canvasHex)
    static let scrim = Color.black.opacity(0.78)
    static let panelBackground = Color(hex: 0x303030)
    static let panelSpecularStroke = Color.white.opacity(0.10)
    static let cardBackground = Color.white.opacity(0.07)
    static let cardHairline = Color.white.opacity(0.08)
    // Matches the native dropdown (`NSPopUpButton` via `PixelmatorPicker`),
    // whose bezel fills with `NSColor.controlColor` (white ~25% in Dark
    // Aqua): translucent, so buttons built on these tokens take the same
    // colour as the dropdown over any surface.
    static let controlSurface = Color(nsColor: .controlColor)
    static let controlSurfaceHover = Color.white.opacity(0.33)
    static let controlSurfacePressed = Color.white.opacity(0.41)
    static let controlHairline = Color.white.opacity(0.15)
    static let toolbarSeparator = Color.white.opacity(0.25)

    // Focused welcome window keeps a slight translucency over its editor palette.
    static let welcomePanelOpacity: Double = 0.92

    // Pixelmator Pro coral-pink accent + foregrounds
    static let accent = Color(hex: 0xFF2D55)
    static let accentHover = Color(hex: 0xFF4267)
    static let accentPressed = Color(hex: 0xD81B43)
    static let onAccent = Color.white
    static let foregroundPrimary = Color.white
    static let foregroundSecondary = Color.white.opacity(0.82)
    static let foregroundTertiary = Color.white.opacity(0.65)
    static let disabledForeground = Color.white.opacity(0.47)

    // Thumbs & tools
    static let thumbBackground = Color.white
    static let thumbShadow = Color.black.opacity(0.48)
    static let thumbnailHairline = Color.white.opacity(0.27)
    static let flagBadgeBackground = Color.black.opacity(0.62)
    static let flagBadgeHairline = Color.white.opacity(0.14)
    static let frameTileHoverRim = Color.white.opacity(0.22)
    static let frameTileRestRim = Color.white.opacity(0.10)
    static let frameTileShadow = Color.black.opacity(0.45)
    static let activeToolBackground = Color.white
    static let activeToolForeground = Color(hex: 0x1A1A1C)
    static let toolHoverBackground = Color.white.opacity(0.10)

    // Slider tracks
    static let sliderTrackEmpty = Color.white.opacity(0.32)
    static let sliderFill = accent
    static let sliderDefaultNotch = Color.white.opacity(0.48)

    // Semantic status + clipping
    static let statusPick = Color(hex: 0x62BA78)
    static let statusWarn = Color(hex: 0xDEA848)
    static let statusReject = Color(hex: 0xEC6054)
    static let clipHighlight = Color(hex: 0xFF2828)
    static let clipShadow = Color(hex: 0x286EFF)

    // Histogram & Curves channel colours
    static let histogramRedFill = Color(hex: 0xEF4B4B, opacity: 0.32)
    static let histogramRedStroke = Color(hex: 0xEF4B4B, opacity: 0.85)
    static let histogramGreenFill = Color(hex: 0x4BD46E, opacity: 0.32)
    static let histogramGreenStroke = Color(hex: 0x4BD46E, opacity: 0.85)
    static let histogramBlueFill = Color(hex: 0x4B8CF5, opacity: 0.32)
    static let histogramBlueStroke = Color(hex: 0x4B8CF5, opacity: 0.85)

    // Selection
    static let selectedSegmentBackground = Color.white.opacity(0.28)

    // Gradient tracks (exact Pixelmator Temperatur / Färbung / CMY vibrancy)
    private static let gradientNeutral = Color(hex: 0x8A8A90)

    static let tempGradient = LinearGradient(
        colors: [Color(hex: 0x1FA4FF), Color(hex: 0xF7BA32)],
        startPoint: .leading,
        endPoint: .trailing
    )

    static let tintGradient = LinearGradient(
        colors: [Color(hex: 0x2BD84E), Color(hex: 0xF030B8)],
        startPoint: .leading,
        endPoint: .trailing
    )

    static let redCyanGradient = LinearGradient(
        colors: [Color(hex: 0xEC4E48), gradientNeutral, Color(hex: 0x42D1DB)],
        startPoint: .leading,
        endPoint: .trailing
    )

    static let greenMagentaGradient = LinearGradient(
        colors: [Color(hex: 0x38D46A), gradientNeutral, Color(hex: 0xF044C8)],
        startPoint: .leading,
        endPoint: .trailing
    )

    static let blueYellowGradient = LinearGradient(
        colors: [Color(hex: 0x3D8BF2), gradientNeutral, Color(hex: 0xF5D033)],
        startPoint: .leading,
        endPoint: .trailing
    )

    // 3-way colour balance wheel (photographic colour wheel: red top,
    // magenta/blue right, cyan bottom, green/yellow left)
    static let colorWheelHueGradient = AngularGradient(
        gradient: Gradient(stops: [
            .init(color: Color(hex: 0xE8583B), location: 0.00),
            .init(color: Color(hex: 0xD64386), location: 0.14),
            .init(color: Color(hex: 0x8A4BD9), location: 0.28),
            .init(color: Color(hex: 0x3C6DEB), location: 0.40),
            .init(color: Color(hex: 0x2FC6D8), location: 0.52),
            .init(color: Color(hex: 0x47C67C), location: 0.64),
            .init(color: Color(hex: 0x99C955), location: 0.76),
            .init(color: Color(hex: 0xDFC64A), location: 0.86),
            .init(color: Color(hex: 0xEC8A3F), location: 0.94),
            .init(color: Color(hex: 0xE8583B), location: 1.00),
        ]),
        center: .center,
        startAngle: .degrees(-90),
        endAngle: .degrees(270)
    )
    static let colorWheelCenter = Color(hex: 0x5F5E62)
    static let colorWheelCrosshair = Color.white.opacity(0.18)
    static let colorWheelArcTrack = Color(hex: 0x555458)
    static let colorWheelSaturationTop = Color(hex: 0xE8574F)
    static let colorWheelBrightnessTop = Color(hex: 0xF4F4F4)
    static let colorWheelHandle = Color(hex: 0xD3D2D5)
    static let colorWheelPuck = Color(hex: 0xCFCED1)
    static let colorWheelSaturationArc = LinearGradient(
        colors: [colorWheelSaturationTop, colorWheelArcTrack],
        startPoint: .top,
        endPoint: .bottom
    )
    static let colorWheelBrightnessArc = LinearGradient(
        colors: [colorWheelBrightnessTop, colorWheelArcTrack],
        startPoint: .top,
        endPoint: .bottom
    )
}

// MARK: - Floating macOS 26 Liquid Glass Inspector Surface

private struct EditorPanelModifier: ViewModifier {
    func body(content: Content) -> some View {
        content
            .glassEffect(.regular, in: .rect(cornerRadius: Radius.panel))
    }
}

extension View {
    func inspectorPanel() -> some View {
        modifier(EditorPanelModifier())
    }
}

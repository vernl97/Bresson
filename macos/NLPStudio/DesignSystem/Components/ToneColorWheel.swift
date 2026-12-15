import SwiftUI

/// Pixelmator-style colour balance wheel (Master or a tonal range): a
/// hue/saturation puck in a neutral-centred colour disk, outer saturation
/// (left) and brightness (right) arcs, and a per-wheel reset button.
struct ToneColorWheel: View {
    let target: ColorBalanceWheelTarget
    let state: ColorBalanceWheelState
    let onChange: (ColorBalanceWheelState) -> Void
    let onDragBegan: () -> Void
    let onDragEnded: () -> Void
    let onReset: () -> Void

    @State private var wheelDragging = false

    private var isModified: Bool {
        abs(state.x) > 0.0005 || abs(state.y) > 0.0005
            || abs(state.saturation) > 0.0005 || abs(state.brightness) > 0.0005
    }

    private var tintDescription: String {
        target == .master ? "the whole image" : target.title.lowercased()
    }

    var body: some View {
        VStack(spacing: Spacing.xs) {
            ZStack {
                wheelDisc
                ColorWheelArcSlider(
                    side: .left,
                    value: state.saturation,
                    gradient: EditorColor.colorWheelSaturationArc,
                    accessibilityLabel: "\(target.title) Saturation",
                    accessibilityIdentifier: "\(target.accessibilityKey)-saturation-arc",
                    onDragBegan: onDragBegan,
                    onDragEnded: onDragEnded,
                    onChange: { value in change { $0.saturation = value } }
                )
                ColorWheelArcSlider(
                    side: .right,
                    value: state.brightness,
                    gradient: EditorColor.colorWheelBrightnessArc,
                    accessibilityLabel: "\(target.title) Brightness",
                    accessibilityIdentifier: "\(target.accessibilityKey)-brightness-arc",
                    onDragBegan: onDragBegan,
                    onDragEnded: onDragEnded,
                    onChange: { value in change { $0.brightness = value } }
                )
            }
            .frame(
                width: EditorMetrics.colorWheelCanvasSize,
                height: EditorMetrics.colorWheelCanvasSize
            )

            Text(target.title)
                .appText(.controlLabel)
                .foregroundStyle(EditorColor.foregroundPrimary)
        }
        .frame(maxWidth: .infinity)
        .overlay(alignment: .topTrailing) { resetButton }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(target.title) Color Balance")
        .accessibilityIdentifier("\(target.accessibilityKey)-color-wheel")
    }

    private var wheelDisc: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            let radius = side / 2
            let center = CGPoint(x: radius, y: radius)
            let puckRadius = EditorMetrics.colorWheelHandleDiameter / 2
            let travel = max(radius - puckRadius - 1, 0)
            let puckCenter = CGPoint(
                x: center.x + state.x * travel,
                y: center.y + state.y * travel
            )
            ZStack {
                Circle()
                    .fill(EditorColor.colorWheelHueGradient)
                Circle()
                    .fill(centerShade(radius: radius))
                crosshair(at: center)
                Circle()
                    .fill(EditorColor.colorWheelPuck)
                    .frame(
                        width: EditorMetrics.colorWheelHandleDiameter,
                        height: EditorMetrics.colorWheelHandleDiameter
                    )
                    .shadow(
                        color: EditorColor.thumbShadow,
                        radius: EditorMetrics.thumbShadowRadius,
                        y: EditorMetrics.thumbShadowYOffset
                    )
                    .position(puckCenter)
            }
            .frame(width: side, height: side)
            .contentShape(Circle())
            .gesture(wheelDragGesture(center: center, radius: radius))
        }
        .frame(
            width: EditorMetrics.colorWheelDiameter,
            height: EditorMetrics.colorWheelDiameter
        )
        .accessibilityElement()
        .accessibilityLabel("\(target.title) Color")
        .accessibilityValue(state.colorDescription)
        .accessibilityAdjustableAction { direction in adjustWheel(direction) }
        .accessibilityIdentifier("\(target.accessibilityKey)-color-puck")
        .help("Drag toward a hue to tint \(tintDescription) · double-click to reset")
        .simultaneousGesture(TapGesture(count: 2).onEnded { resetPoint() })
    }

    private var resetButton: some View {
        Button(action: onReset) {
            Image(systemName: "arrow.counterclockwise")
                .appText(.micro)
        }
        .buttonStyle(PixelmatorIconButtonStyle(diameter: 22))
        .disabled(!isModified)
        .help("Reset \(target.title) color balance")
        .accessibilityLabel("Reset \(target.title) Color Balance")
        .accessibilityIdentifier("\(target.accessibilityKey)-color-reset")
    }

    private func centerShade(radius: CGFloat) -> RadialGradient {
        RadialGradient(
            gradient: Gradient(stops: [
                .init(color: EditorColor.colorWheelCenter, location: 0.0),
                .init(color: EditorColor.colorWheelCenter.opacity(0.78), location: 0.22),
                .init(color: EditorColor.colorWheelCenter.opacity(0.28), location: 0.56),
                .init(color: EditorColor.colorWheelCenter.opacity(0.0), location: 0.98),
            ]),
            center: .center,
            startRadius: 0,
            endRadius: radius
        )
    }

    private func crosshair(at center: CGPoint) -> some View {
        ZStack {
            Rectangle()
                .fill(EditorColor.colorWheelCrosshair)
                .frame(width: 24, height: 1)
            Rectangle()
                .fill(EditorColor.colorWheelCrosshair)
                .frame(width: 1, height: 24)
        }
        .position(center)
        .allowsHitTesting(false)
    }

    private func wheelDragGesture(center: CGPoint, radius: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { value in
                if !wheelDragging {
                    wheelDragging = true
                    onDragBegan()
                }
                let reach = max(radius - 1, 1)
                let nx = Double((value.location.x - center.x) / reach)
                let ny = Double((value.location.y - center.y) / reach)
                let length = hypot(nx, ny)
                let scale = length > 1 ? 1 / length : 1
                change {
                    $0.x = nx * scale
                    $0.y = ny * scale
                }
            }
            .onEnded { _ in
                if wheelDragging {
                    wheelDragging = false
                    onDragEnded()
                }
            }
    }

    private func change(_ mutate: (inout ColorBalanceWheelState) -> Void) {
        var next = state
        mutate(&next)
        guard next != state else { return }
        onChange(next)
    }

    private func resetPoint() {
        guard abs(state.x) > 0.0005 || abs(state.y) > 0.0005 else { return }
        onDragBegan()
        change {
            $0.x = 0
            $0.y = 0
        }
        onDragEnded()
    }

    private func adjustWheel(_ direction: AccessibilityAdjustmentDirection) {
        let delta = direction == .increment ? 0.05 : -0.05
        let length = hypot(state.x, state.y)
        let ux = length > 0.0005 ? state.x / length : 0
        let uy = length > 0.0005 ? state.y / length : -1
        let nextRadius = min(max(length + delta, 0), 1)
        guard abs(nextRadius - length) > 0.0005 else { return }
        onDragBegan()
        change {
            $0.x = ux * nextRadius
            $0.y = uy * nextRadius
        }
        onDragEnded()
    }
}

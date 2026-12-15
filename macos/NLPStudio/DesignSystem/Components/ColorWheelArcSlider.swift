import SwiftUI

/// One outer arc of a `ToneColorWheel`: a circular slider around the wheel
/// with a gradient track (top = higher value) and a draggable handle.
struct ColorWheelArcSlider: View {
    enum Side: Sendable {
        case left, right
    }

    let side: Side
    /// -1...1; the handle sits halfway up at 0, at the top for +1.
    let value: Double
    let gradient: LinearGradient
    let accessibilityLabel: String
    let accessibilityIdentifier: String
    let onDragBegan: () -> Void
    let onDragEnded: () -> Void
    let onChange: (Double) -> Void

    @State private var isDragging = false

    private let halfSpan = 52.0
    private let lineWidth: CGFloat = 4

    var body: some View {
        GeometryReader { proxy in
            let sideLength = min(proxy.size.width, proxy.size.height)
            let center = CGPoint(x: proxy.size.width / 2, y: proxy.size.height / 2)
            let radius = sideLength / 2 - EditorMetrics.colorWheelHandleDiameter / 2
            let handle = handlePoint(center: center, radius: radius)
            ZStack {
                WheelArcGeometry.path(
                    center: center,
                    radius: radius,
                    startDegrees: startDegrees,
                    endDegrees: endDegrees
                )
                .stroke(gradient, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))

                Circle()
                    .fill(EditorColor.colorWheelHandle)
                    .frame(
                        width: EditorMetrics.colorWheelHandleDiameter,
                        height: EditorMetrics.colorWheelHandleDiameter
                    )
                    .shadow(
                        color: EditorColor.thumbShadow,
                        radius: EditorMetrics.thumbShadowRadius,
                        y: EditorMetrics.thumbShadowYOffset
                    )
                    .position(handle)
            }
            .frame(width: proxy.size.width, height: proxy.size.height)
            .contentShape(
                ArcHitShape(
                    center: center,
                    radius: radius,
                    startDegrees: startDegrees,
                    endDegrees: endDegrees,
                    lineWidth: 26
                )
            )
            .gesture(dragGesture(center: center))
        }
        .frame(
            width: EditorMetrics.colorWheelCanvasSize,
            height: EditorMetrics.colorWheelCanvasSize
        )
        .accessibilityElement()
        .accessibilityLabel(accessibilityLabel)
        .accessibilityValue(percentDescription)
        .accessibilityAdjustableAction { direction in adjust(direction) }
        .accessibilityIdentifier(accessibilityIdentifier)
        .help("Drag to adjust \(accessibilityLabel.lowercased()) · double-click to reset")
        .simultaneousGesture(TapGesture(count: 2).onEnded { reset() })
    }

    private var startDegrees: Double {
        switch side {
        case .right: -halfSpan
        case .left: 180 - halfSpan
        }
    }

    private var endDegrees: Double {
        switch side {
        case .right: halfSpan
        case .left: 180 + halfSpan
        }
    }

    private var percentDescription: String {
        "\(Int((value * 100).rounded()))%"
    }

    private func handlePoint(center: CGPoint, radius: CGFloat) -> CGPoint {
        let degrees = switch side {
        case .right: -value * halfSpan
        case .left: 180 + value * halfSpan
        }
        let radians = degrees * .pi / 180
        return CGPoint(
            x: center.x + CGFloat(cos(radians)) * radius,
            y: center.y + CGFloat(sin(radians)) * radius
        )
    }

    private func dragGesture(center: CGPoint) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
            .onChanged { event in
                if !isDragging {
                    isDragging = true
                    onDragBegan()
                }
                let dx = Double(event.location.x - center.x)
                let dy = Double(event.location.y - center.y)
                let degrees = atan2(dy, dx) * 180 / .pi
                let raw: Double
                switch side {
                case .right:
                    raw = -degrees / halfSpan
                case .left:
                    var delta = degrees - 180
                    if delta > 180 { delta -= 360 } else if delta < -180 { delta += 360 }
                    raw = delta / halfSpan
                }
                let next = min(max(raw, -1), 1)
                if abs(next - value) > 0.0001 {
                    onChange(next)
                }
            }
            .onEnded { _ in
                if isDragging {
                    isDragging = false
                    onDragEnded()
                }
            }
    }

    private func adjust(_ direction: AccessibilityAdjustmentDirection) {
        let delta = direction == .increment ? 0.05 : -0.05
        let next = min(max(value + delta, -1), 1)
        guard abs(next - value) > 0.0001 else { return }
        onDragBegan()
        onChange(next)
        onDragEnded()
    }

    private func reset() {
        guard abs(value) > 0.0001 else { return }
        onDragBegan()
        onChange(0)
        onDragEnded()
    }
}

/// Shared arc geometry: samples the short arc with the screen's y-down
/// convention (0° right, 90° down) so the handle and track always agree.
enum WheelArcGeometry {
    static func path(
        center: CGPoint, radius: CGFloat, startDegrees: Double, endDegrees: Double
    ) -> Path {
        var path = Path()
        let steps = 40
        for index in 0...steps {
            let t = Double(index) / Double(steps)
            let radians = (startDegrees + (endDegrees - startDegrees) * t) * .pi / 180
            let point = CGPoint(
                x: center.x + CGFloat(cos(radians)) * radius,
                y: center.y + CGFloat(sin(radians)) * radius
            )
            if index == 0 {
                path.move(to: point)
            } else {
                path.addLine(to: point)
            }
        }
        return path
    }
}

private struct ArcHitShape: Shape {
    let center: CGPoint
    let radius: CGFloat
    let startDegrees: Double
    let endDegrees: Double
    let lineWidth: CGFloat

    func path(in rect: CGRect) -> Path {
        WheelArcGeometry.path(
            center: center,
            radius: radius,
            startDegrees: startDegrees,
            endDegrees: endDegrees
        )
        .strokedPath(StrokeStyle(lineWidth: lineWidth, lineCap: .round))
    }
}

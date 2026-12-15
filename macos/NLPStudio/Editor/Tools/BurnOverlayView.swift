import AppKit
import SwiftUI

/// Dodge & burn brush on the canvas: a dual-ring cursor (outer radius,
/// inner feather ring, +/−/× glyph) with live Option/Alt swap of
/// Dodge↔Burn. Dragging paints a live `WireBurnStroke` through
/// `store.burnUpdatePending`; release commits it via
/// `store.burnCommitStroke`, so a plain click is a single dab. Space
/// held switches to panning instead (handled by the gesture overlay).
struct BurnOverlayView: View {
    @Bindable var store: EditorStore
    let imageRect: CGRect

    /// Screen points the pointer moves before the stroke gets a new point.
    private static let pointStep: CGFloat = Spacing.xxs

    @State private var hoverPoint: CGPoint?
    @State private var strokePoints: [[Float]] = [] // UV pairs, appended incrementally
    @State private var lastStrokeScreen: CGPoint?
    @State private var strokeMode: BurnBrushMode = .dodge
    @State private var isPainting = false
    @State private var altHeld = false
    @State private var isSpaceHeld = false
    @State private var flagsMonitor: Any?

    private var brushScreenRadius: CGFloat {
        store.screenRadius(store.burnState.radius, imageRect: imageRect)
    }
    private var spacePanning: Bool { isSpaceHeld }

    /// The panel mode, swapped Dodge↔Burn while Option is held.
    private var effectiveMode: BurnBrushMode {
        let mode = isPainting ? strokeMode : store.burnState.mode
        guard altHeld else { return mode }
        switch mode {
        case .dodge: return .burn
        case .burn: return .dodge
        case .erase: return .erase
        }
    }

    private var cursorPoint: CGPoint? { isPainting ? lastStrokeScreen : hoverPoint }

    var body: some View {
        ZStack {
            Canvas { ctx, _ in drawRings(in: &ctx) }
            if let point = cursorPoint, imageRect.contains(point), !spacePanning {
                Text(glyph)
                    .appText(.caption)
                    .foregroundStyle(EditorColor.thumbBackground.opacity(0.78))
                    .position(x: point.x, y: point.y)
            }
            Color.clear.contentShape(Rectangle())
                .gesture(dragGesture)
                .onContinuousHover { phase in
                    switch phase {
                    case .active(let point):
                        if hoverPoint != point {
                            hoverPoint = point
                            if !spacePanning { NSCursor.crosshair.set() }
                        }
                    case .ended:
                        if hoverPoint != nil { hoverPoint = nil }
                        NSCursor.arrow.set()
                    }
                }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onAppear { installFlagsMonitor() }
        .onDisappear { removeFlagsMonitor() }
        .accessibilityIdentifier("burn-overlay")
    }

    private var glyph: String {
        switch effectiveMode {
        case .dodge: return "+"
        case .burn: return "−"
        case .erase: return "×"
        }
    }

    // MARK: - Option-key tracking

    private func installFlagsMonitor() {
        let held = NSEvent.modifierFlags.contains(.option)
        if altHeld != held { altHeld = held }
        // Space is a plain key, not a modifier flag: watch key events too.
        flagsMonitor = NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged, .keyDown, .keyUp]) { event in
            if event.type == .flagsChanged {
                let alt = event.modifierFlags.contains(.option)
                if altHeld != alt { altHeld = alt }
            } else if event.keyCode == 49 {
                let held = event.type == .keyDown
                if isSpaceHeld != held { isSpaceHeld = held }
            }
            return event
        }
    }

    private func removeFlagsMonitor() {
        if let monitor = flagsMonitor { NSEvent.removeMonitor(monitor) }
        flagsMonitor = nil
        if isSpaceHeld { isSpaceHeld = false }
    }

    // MARK: - Drawing (mirrors Rust `burn_overlay` rings)

    private func drawRings(in ctx: inout GraphicsContext) {
        guard let point = cursorPoint, imageRect.contains(point), !spacePanning else { return }
        ring(center: point, radius: brushScreenRadius,
             color: EditorColor.thumbBackground.opacity(effectiveMode == .erase ? 0.55 : 0.82), in: &ctx)
        let inner = brushScreenRadius * (1 - CGFloat(store.burnState.feather) / 100)
        if inner > 2, store.burnState.feather > 0 {
            ring(center: point, radius: inner, color: EditorColor.thumbBackground.opacity(0.43), in: &ctx)
        }
    }

    private func ring(center: CGPoint, radius r: CGFloat, color: Color, in ctx: inout GraphicsContext) {
        let rect = CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2)
        ctx.stroke(Path(ellipseIn: rect), with: .color(EditorColor.thumbShadow), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth * 2))
        ctx.stroke(Path(ellipseIn: rect), with: .color(color), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth))
    }

    // MARK: - Painting

    /// Strokes are stored in source-image UV, not display UV: with a crop,
    /// straighten or turn the two differ, so painting must go through the
    /// session's canvas map or the dab lands away from the cursor.
    private func sourceUV(at point: CGPoint) -> CGPoint? {
        guard imageRect.width > 0, imageRect.height > 0 else { return nil }
        let clamped = CGPoint(
            x: min(max(point.x, imageRect.minX), imageRect.maxX),
            y: min(max(point.y, imageRect.minY), imageRect.maxY)
        )
        guard let uv = store.canvasToUV(point: clamped, imageRect: imageRect),
              uv.count >= 2 else { return nil }
        return CGPoint(x: CGFloat(uv[0]), y: CGFloat(uv[1]))
    }

    private func makeStroke() -> WireBurnStroke {
        let mode = effectiveMode
        let ev: Float = mode == .dodge ? store.burnState.ev : mode == .burn ? -store.burnState.ev : 0
        return WireBurnStroke(
            points: strokePoints,
            radius: store.burnState.radius,
            feather: store.burnState.feather,
            flow: store.burnState.flow,
            ev: ev,
            erase: mode == .erase
        )
    }

    private var dragGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { value in
                guard !spacePanning else { return }
                if !isPainting {
                    guard imageRect.contains(value.startLocation),
                          let first = sourceUV(at: value.startLocation) else { return }
                    strokeMode = effectiveMode
                    isPainting = true
                    strokePoints = [[Float(first.x), Float(first.y)]]
                    lastStrokeScreen = value.startLocation
                    store.burnUpdatePending(makeStroke())
                    return
                }
                if let last = lastStrokeScreen,
                   hypot(value.location.x - last.x, value.location.y - last.y) >= Self.pointStep,
                   let next = sourceUV(at: value.location) {
                    strokePoints.append([Float(next.x), Float(next.y)])
                    lastStrokeScreen = value.location
                    store.burnUpdatePending(makeStroke())
                }
            }
            .onEnded { _ in
                guard isPainting else { return }
                defer { isPainting = false; strokePoints = []; lastStrokeScreen = nil }
                // A click is a single dab: one point, committed the same way.
                if store.pendingBurnStroke == nil { store.burnUpdatePending(makeStroke()) }
                store.burnCommitStroke()
            }
    }
}

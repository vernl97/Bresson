import AppKit
import SwiftUI

/// The pending crop on the canvas: darkened surround, crop rectangle from
/// `store.cropState.insets` (percent L/T/R/B) inside `imageRect`, eight
/// drag handles plus interior move, the rule-of-thirds grid per
/// `cropState.gridMode`, and the level line that straightens on release.
/// Drag math mirrors Rust `crop/overlay.rs` and `lock_aspect`.
struct CropOverlayView: View {
    @Bindable var store: EditorStore
    let imageRect: CGRect

    private enum Handle { case move, left, right, top, bottom, topLeft, topRight, bottomLeft, bottomRight }

    @State private var activeHandle: Handle?
    @State private var startInsets: [Float] = [0, 0, 0, 0]
    @State private var isDragging = false
    @State private var levelStart: CGPoint?
    @State private var levelCurrent: CGPoint?

    /// Points from a crop edge at which a drag grabs that edge/corner.
    private static let hitSlop: CGFloat = Spacing.m

    private var insets: [Float] { store.cropState.insets.count == 4 ? store.cropState.insets : [0, 0, 0, 0] }

    private var cropRect: CGRect {
        let ins = insets
        return CGRect(
            x: imageRect.minX + imageRect.width * CGFloat(ins[0]) / 100,
            y: imageRect.minY + imageRect.height * CGFloat(ins[1]) / 100,
            width: imageRect.width * CGFloat(max(100 - ins[0] - ins[2], 0.01)) / 100,
            height: imageRect.height * CGFloat(max(100 - ins[1] - ins[3], 0.01)) / 100
        )
    }

    private var showsGrid: Bool {
        switch store.cropState.gridMode {
        case .always: return true
        case .auto: return isDragging || levelCurrent != nil
        case .never: return false
        }
    }

    var body: some View {
        ZStack {
            Canvas { ctx, size in draw(in: &ctx, canvasSize: size) }
            Color.clear.contentShape(Rectangle())
                .gesture(dragGesture)
                .onContinuousHover { updateCursor($0) }
        }
        .accessibilityIdentifier("crop-overlay")
    }

    // MARK: - Drawing

    private func draw(in ctx: inout GraphicsContext, canvasSize: CGSize) {
        let rect = cropRect
        // Dim the full canvas outside the crop box; over the EditorColor.canvas
        // studio workspace this is a visual no-op while guaranteeing 100% coverage
        // of the cropped-out photo with no sub-pixel edge seams.
        var mask = Path()
        mask.addRect(CGRect(origin: .zero, size: canvasSize))
        mask.addRect(rect)
        ctx.fill(mask, with: .color(EditorColor.canvas.opacity(0.8)), style: FillStyle(eoFill: true))
        let frame = Path(rect)
        ctx.stroke(frame, with: .color(EditorColor.thumbShadow), style: StrokeStyle(lineWidth: EditorMetrics.sliderTrackHeight))
        ctx.stroke(frame, with: .color(EditorColor.thumbBackground), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth * 2))
        if showsGrid {
            var grid = Path()
            for k in 1...2 {
                let x = rect.minX + rect.width * CGFloat(k) / 3
                let y = rect.minY + rect.height * CGFloat(k) / 3
                grid.move(to: CGPoint(x: x, y: rect.minY)); grid.addLine(to: CGPoint(x: x, y: rect.maxY))
                grid.move(to: CGPoint(x: rect.minX, y: y)); grid.addLine(to: CGPoint(x: rect.maxX, y: y))
            }
            ctx.stroke(grid, with: .color(EditorColor.thumbBackground.opacity(0.35)), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth))
        }
        drawHandles(in: &ctx, rect: rect)
        drawLevelLine(in: &ctx)
    }

    private func drawHandles(in ctx: inout GraphicsContext, rect: CGRect) {
        let len = min(22, min(rect.width, rect.height) / 3)
        for (corner, sx, sy) in cornerData(rect) {
            var path = Path()
            path.move(to: corner); path.addLine(to: CGPoint(x: corner.x + len * sx, y: corner.y))
            path.move(to: corner); path.addLine(to: CGPoint(x: corner.x, y: corner.y + len * sy))
            ctx.stroke(path, with: .color(EditorColor.thumbShadow), style: StrokeStyle(lineWidth: EditorMetrics.sliderTrackHeight, lineCap: .square))
            ctx.stroke(path, with: .color(EditorColor.thumbBackground), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth * 2, lineCap: .square))
        }
        // Edge grips: short white bars centred on each edge, as in Pixelmator.
        let thickness: CGFloat = Spacing.xs
        let length = min(18, min(rect.width, rect.height) / 4)
        for (center, size) in edgeData(rect, length: length, thickness: thickness) {
            let bar = CGRect(
                x: center.x - size.width / 2, y: center.y - size.height / 2,
                width: size.width, height: size.height)
            ctx.fill(Path(roundedRect: bar, cornerRadius: thickness / 2),
                     with: .color(EditorColor.thumbShadow))
            let inner = bar.insetBy(dx: EditorMetrics.hairlineWidth, dy: EditorMetrics.hairlineWidth)
            ctx.fill(Path(roundedRect: inner, cornerRadius: thickness / 2),
                     with: .color(EditorColor.thumbBackground))
        }
    }

    private func edgeData(_ rect: CGRect, length: CGFloat, thickness: CGFloat) -> [(CGPoint, CGSize)] {
        [
            (CGPoint(x: rect.midX, y: rect.minY), CGSize(width: length, height: thickness)),
            (CGPoint(x: rect.midX, y: rect.maxY), CGSize(width: length, height: thickness)),
            (CGPoint(x: rect.minX, y: rect.midY), CGSize(width: thickness, height: length)),
            (CGPoint(x: rect.maxX, y: rect.midY), CGSize(width: thickness, height: length)),
        ]
    }

    private func drawLevelLine(in ctx: inout GraphicsContext) {
        guard let a = levelStart, let b = levelCurrent else { return }
        var line = Path(); line.move(to: a); line.addLine(to: b)
        ctx.stroke(line, with: .color(EditorColor.thumbShadow), style: StrokeStyle(lineWidth: EditorMetrics.sliderTrackHeight, lineCap: .round))
        ctx.stroke(line, with: .color(EditorColor.accent), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth * 2, lineCap: .round))
        for end in [a, b] {
            let r = CGRect(x: end.x - Spacing.xs, y: end.y - Spacing.xs, width: Spacing.s, height: Spacing.s)
            ctx.fill(Path(ellipseIn: r), with: .color(EditorColor.accent))
            ctx.stroke(Path(ellipseIn: r), with: .color(EditorColor.thumbBackground), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth))
        }
    }

    private func cornerData(_ rect: CGRect) -> [(CGPoint, CGFloat, CGFloat)] {
        [(CGPoint(x: rect.minX, y: rect.minY), 1, 1), (CGPoint(x: rect.maxX, y: rect.minY), -1, 1),
         (CGPoint(x: rect.minX, y: rect.maxY), 1, -1), (CGPoint(x: rect.maxX, y: rect.maxY), -1, -1)]
    }

    // MARK: - Hit testing (mirrors Rust `crop_hit`)

    private func hitHandle(at pos: CGPoint) -> Handle? {
        let r = cropRect
        let nearX = { (v: CGFloat) in abs(pos.x - v) < Self.hitSlop }
        let nearY = { (v: CGFloat) in abs(pos.y - v) < Self.hitSlop }
        let inX = pos.x > r.minX - Self.hitSlop && pos.x < r.maxX + Self.hitSlop
        let inY = pos.y > r.minY - Self.hitSlop && pos.y < r.maxY + Self.hitSlop
        switch (nearX(r.minX), nearX(r.maxX), nearY(r.minY), nearY(r.maxY)) {
        case (true, _, true, _): return .topLeft
        case (_, true, true, _): return .topRight
        case (true, _, _, true): return .bottomLeft
        case (_, true, _, true): return .bottomRight
        default: break
        }
        if nearX(r.minX), inY { return .left }
        if nearX(r.maxX), inY { return .right }
        if nearY(r.minY), inX { return .top }
        if nearY(r.maxY), inX { return .bottom }
        return r.contains(pos) ? .move : nil
    }

    private func updateCursor(_ phase: HoverPhase) {
        guard case .active(let pos) = phase else { NSCursor.arrow.set(); return }
        if store.cropState.levelArmed { NSCursor.crosshair.set(); return }
        switch hitHandle(at: pos) {
        case .left, .right: NSCursor.resizeLeftRight.set()
        case .top, .bottom: NSCursor.resizeUpDown.set()
        case .topLeft, .bottomRight: NSCursor.frameResize(position: .topLeft, directions: .all).set()
        case .topRight, .bottomLeft: NSCursor.frameResize(position: .topRight, directions: .all).set()
        case .move: NSCursor.openHand.set()
        case nil: NSCursor.arrow.set()
        }
    }

    // MARK: - Dragging (mirrors Rust `handle_crop_drag`)

    private var dragGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { value in
                if store.cropState.levelArmed {
                    if levelStart == nil { levelStart = value.startLocation }
                    levelCurrent = value.location
                    return
                }
                if activeHandle == nil {
                    activeHandle = hitHandle(at: value.startLocation)
                    startInsets = insets
                }
                guard let handle = activeHandle else { return }
                isDragging = true
                applyDrag(translation: value.translation, handle: handle)
            }
            .onEnded { _ in
                if store.cropState.levelArmed { finishLevelLine() }
                activeHandle = nil
                isDragging = false
            }
    }

    private func applyDrag(translation: CGSize, handle: Handle) {
        guard imageRect.width > 0, imageRect.height > 0 else { return }
        let dx = Float(translation.width) / Float(imageRect.width) * 100
        let dy = Float(translation.height) / Float(imageRect.height) * 100
        var ins = startInsets
        let (l, t, r, b) = (ins[0], ins[1], ins[2], ins[3])
        if handle == .move {
            let mx = min(max(dx, -l), r), my = min(max(dy, -t), b)
            ins = [l + mx, t + my, r - mx, b - my]
        } else {
            if handle == .left || handle == .topLeft || handle == .bottomLeft { ins[0] = min(max(l + dx, 0), 95 - r) }
            if handle == .right || handle == .topRight || handle == .bottomRight { ins[2] = min(max(r - dx, 0), 95 - l) }
            if handle == .top || handle == .topLeft || handle == .topRight { ins[1] = min(max(t + dy, 0), 95 - b) }
            if handle == .bottom || handle == .bottomLeft || handle == .bottomRight { ins[3] = min(max(b - dy, 0), 95 - t) }
            if let k = lockedRatioK() { ins = Self.lockAspect(ins, handle: handle, k: k) }
        }
        store.cropState.insets = ins
    }

    /// Percent-space ratio correction for the locked aspect, as in Rust.
    private func lockedRatioK() -> Float? {
        guard store.cropState.aspect != "Free", imageRect.height > 0 else { return nil }
        let frame = Float(imageRect.width / imageRect.height)
        guard let ratio = Self.aspectRatio(variant: store.cropState.aspect, frame: frame), frame > 0 else { return nil }
        return ratio / frame
    }

    /// Rust `CropAspect` variant ratios (short : long flipped by orientation).
    private static func aspectRatio(variant: String, frame: Float) -> Float? {
        let shortLong: Float?
        switch variant {
        case "Original": return frame
        case "Free": return nil
        case "Square": shortLong = 1
        case "OneTwo": shortLong = 1.0 / 2.0
        case "TwoThree": shortLong = 2.0 / 3.0
        case "ThreeFour": shortLong = 3.0 / 4.0
        case "FourFive": shortLong = 4.0 / 5.0
        case "FiveSeven": shortLong = 5.0 / 7.0
        case "LetterSheet": shortLong = 8.5 / 11.0
        case "NineSixteen": shortLong = 9.0 / 16.0
        default: return nil
        }
        guard let sl = shortLong else { return nil }
        return frame >= 1 ? 1 / sl : sl
    }

    /// Port of Rust `lock_aspect` (percent space).
    private static func lockAspect(_ input: [Float], handle: Handle, k: Float) -> [Float] {
        var ins = input
        let (l, t, r, b) = (ins[0], ins[1], ins[2], ins[3])
        let w = 100 - l - r, h = 100 - t - b
        switch handle {
        case .topLeft, .topRight, .bottomLeft, .bottomRight:
            let left = handle == .topLeft || handle == .bottomLeft
            let top = handle == .topLeft || handle == .topRight
            let nw = max(min(max(w, h * k), min(100 - (left ? r : l), (100 - (top ? b : t)) * k)), 1)
            let nh = nw / k
            ins[left ? 0 : 2] = left ? 100 - r - nw : 100 - l - nw
            ins[top ? 1 : 3] = top ? 100 - b - nh : 100 - t - nh
        case .left, .right:
            let cy = t + h / 2
            let nw = max(min(min(w, 100 - (handle == .left ? r : l)), 2 * min(cy, 100 - cy) * k), 1)
            let nh = nw / k
            ins[handle == .left ? 0 : 2] = handle == .left ? 100 - r - nw : 100 - l - nw
            ins[1] = cy - nh / 2; ins[3] = 100 - cy - nh / 2
        case .top, .bottom:
            let cx = l + w / 2
            let nh = max(min(min(h, 100 - (handle == .top ? b : t)), 2 * min(cx, 100 - cx) / k), 1)
            let nw = nh * k
            ins[handle == .top ? 1 : 3] = handle == .top ? 100 - b - nh : 100 - t - nh
            ins[0] = cx - nw / 2; ins[2] = 100 - cx - nw / 2
        case .move: break
        }
        return ins
    }

    /// Straighten from the drawn line (Rust `handle_level_drag`): tilt from
    /// the nearest axis, undone, rounded to a tenth of a degree.
    private func finishLevelLine() {
        defer { levelStart = nil; levelCurrent = nil; store.cropState.levelArmed = false }
        guard let a = levelStart, let b = levelCurrent else { return }
        let dx = Double(b.x - a.x), dy = Double(b.y - a.y)
        guard (dx * dx + dy * dy).squareRoot() > 24 else { return }
        var tilt = atan2(dy, dx) * 180 / .pi
        tilt -= (tilt / 90).rounded() * 90
        let angle = min(max(Double(store.cropState.angle) - tilt, -45), 45)
        store.cropState.angle = Float((angle * 10).rounded() / 10)
    }
}

import AppKit
import SwiftUI

/// Spot healing on the canvas: spots and their sources as circles/stroke
/// outlines via `store.canvasToScreen(uv:imageRect:)`, click to place a
/// speck or drag to paint a stroke (`store.healPlaceSpot`), drag a spot,
/// its source or its rim to move/resize (committed on release), and a
/// hover brush ring. Visibility follows `healState.overlayMode`,
/// mirroring Rust `heal/overlay.rs` + `heal/interact.rs`.
struct HealOverlayView: View {
    @Bindable var store: EditorStore
    let imageRect: CGRect

    private enum DragMode { case painting, moving(index: Int, grab: HealGrab, offset: CGPoint), resizing(index: Int) }

    @State private var affine = AffineMap.identity
    @State private var affineKey: GeometryKey?
    @State private var hoverPoint: CGPoint?
    @State private var dragMode: DragMode?
    @State private var workingSpot: WireHealSpot?
    @State private var paintPoints: [CGPoint] = [] // UV points, converted on place
    @State private var lastPaintScreen: CGPoint?
    @State private var dragStartScreen: CGPoint?
    @State private var dragMoved = false
    @State private var isSpaceHeld = false

    private var spots: [WireHealSpot] { store.settings.heal }
    private var geometryKey: GeometryKey {
        GeometryKey(
            imageRect: imageRect,
            frameIndex: store.editor?.index ?? -1,
            framePath: store.editor?.frame.path ?? "",
            sourceSize: store.editor?.source_size,
            crop: store.settings.crop,
            straighten: store.settings.straighten,
            rotation: store.settings.rotation,
            flipH: store.settings.flip_h
        )
    }
    private var brushScreenRadius: CGFloat {
        store.screenRadius(store.healState.radius, imageRect: imageRect)
    }
    /// Screen points per unit of source-fraction radius.
    private var radiusScale: CGFloat { store.screenRadius(1, imageRect: imageRect) }
    private var spacePanning: Bool { isSpaceHeld }
    private var dragIndex: Int? {
        switch dragMode { case .moving(let i, _, _), .resizing(let i): return i; case .painting, nil: return nil }
    }
    var body: some View {
        ZStack {
            Canvas { ctx, _ in draw(in: &ctx) }
            Color.clear.contentShape(Rectangle())
                .gesture(dragGesture)
                .onContinuousHover { phase in
                    switch phase {
                    case .active(let point):
                        guard hoverPoint != point else { return }
                        hoverPoint = point
                        updateCursor(at: point)
                    case .ended:
                        if hoverPoint != nil { hoverPoint = nil }
                        NSCursor.arrow.set()
                    }
                }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onChange(of: geometryKey, initial: true) { _, key in
            refreshAffine(for: key)
        }
        .spaceKeyMonitor(isHeld: $isSpaceHeld)
        .accessibilityIdentifier("heal-overlay")
    }
    // Mapping: spot UVs stay in wire [Float] form until mapped to screen
    private func makeAffine() -> AffineMap {
        guard let p00 = store.canvasToScreen(uv: [0, 0], imageRect: imageRect),
              let p10 = store.canvasToScreen(uv: [1, 0], imageRect: imageRect),
              let p01 = store.canvasToScreen(uv: [0, 1], imageRect: imageRect) else {
            return .identity
        }
        return AffineMap(
            origin: p00,
            xAxis: CGPoint(x: p10.x - p00.x, y: p10.y - p00.y),
            yAxis: CGPoint(x: p01.x - p00.x, y: p01.y - p00.y)
        )
    }
    private func refreshAffine(for key: GeometryKey) {
        let next = makeAffine()
        if affineKey != key { affineKey = key }
        if affine != next { affine = next }
    }
    private func resolvedAffine() -> AffineMap {
        affineKey == geometryKey ? affine : makeAffine()
    }
    /// Spots are stored in source-image UV, not display UV: with a crop,
    /// straighten or turn the two differ, so placing and moving must go
    /// through the session's canvas map.
    private func sourceUV(at p: CGPoint) -> CGPoint? {
        guard imageRect.width > 0, imageRect.height > 0 else { return nil }
        let clamped = HealSpotGeometry.clamped(p, to: imageRect)
        guard let uv = store.canvasToUV(point: clamped, imageRect: imageRect),
              uv.count >= 2 else { return nil }
        return CGPoint(x: CGFloat(uv[0]), y: CGFloat(uv[1]))
    }
    private func drawnSpot(at index: Int) -> WireHealSpot {
        if let workingSpot, dragIndex == index { return workingSpot }
        return spots[index]
    }
    // Visibility (Rust `spot_shown`)
    private func spotShown(index: Int) -> Bool {
        switch store.healState.overlayMode {
        case .always: return true
        case .auto: return hoverPoint != nil || dragMode != nil
        case .selected: return store.healState.selectedIndex == index
        case .never: return false
        }
    }
    // Drawing
    private func draw(in ctx: inout GraphicsContext) {
        let selected = store.healState.selectedIndex
        let map = resolvedAffine()
        var geos = [SpotGeo?](repeating: nil, count: spots.count)
        for index in spots.indices where spotShown(index: index) {
            let spot = drawnSpot(at: index)
            geos[index] = SpotGeo(
                points: HealSpotGeometry.points(spot, map: map),
                source: index == selected ? HealSpotGeometry.sourcePoints(spot, map: map) : [],
                radius: store.screenRadius(spot.radius, imageRect: imageRect)
            )
        }
        // One hover hit-test per draw pass, shared by every spot and the ring.
        let hovered = hoveredSpot(geos: geos)
        for index in spots.indices {
            guard let geo = geos[index] else { continue }
            drawSpot(index: index, geo: geo, hoveredIndex: hovered?.index, in: &ctx)
        }
        if !paintPoints.isEmpty {
            outline(paintPoints.map { map.point($0) }, radius: brushScreenRadius, color: EditorColor.thumbBackground, width: 1.5, in: &ctx)
        }
        drawHoverRing(hovered: hovered, in: &ctx)
    }
    private func drawSpot(index: Int, geo: SpotGeo, hoveredIndex: Int?, in ctx: inout GraphicsContext) {
        let spot = drawnSpot(at: index)
        let pts = geo.points
        let r = geo.radius
        if store.healState.selectedIndex == index {
            drawArrow(in: &ctx, from: geo.source.first, to: pts.first, fromRadius: r, toRadius: r, isStroke: spot.path.count > 1)
            outline(geo.source, radius: r, color: EditorColor.thumbBackground, width: 1, in: &ctx)
            outline(pts, radius: r, color: EditorColor.thumbBackground, width: 2, in: &ctx)
        } else {
            outline(pts, radius: r, color: EditorColor.thumbBackground.opacity(hoveredIndex == index ? 0.9 : 0.47), width: 1, in: &ctx)
        }
    }
    private func outline(_ pts: [CGPoint], radius r: CGFloat, color: Color, width: CGFloat, in ctx: inout GraphicsContext) {
        guard let first = pts.first else { return }
        if pts.count < 2 { ring(center: first, radius: r, color: color, width: width, in: &ctx); return }
        var path = Path(); path.move(to: first)
        for p in pts.dropFirst() { path.addLine(to: p) }
        if r >= 2 {
            var style = StrokeStyle(lineWidth: r * 2, lineCap: .round, lineJoin: .round)
            ctx.stroke(path, with: .color(EditorColor.thumbShadow.opacity(0.5)), style: style)
            ctx.stroke(path, with: .color(color.opacity(0.3)), style: style)
            style.lineWidth = width + EditorMetrics.hairlineWidth * 2
            ctx.stroke(path, with: .color(EditorColor.thumbShadow.opacity(0.5)), style: style)
            style.lineWidth = width
            ctx.stroke(path, with: .color(color), style: style)
        } else {
            ctx.stroke(path, with: .color(EditorColor.thumbShadow.opacity(0.5)), style: StrokeStyle(lineWidth: width + 1.5, lineCap: .round, lineJoin: .round))
            ctx.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round))
        }
    }
    private func ring(center: CGPoint, radius r: CGFloat, color: Color, width: CGFloat, in ctx: inout GraphicsContext) {
        let rect = CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2)
        ctx.stroke(Path(ellipseIn: rect), with: .color(EditorColor.thumbShadow), style: StrokeStyle(lineWidth: width + 1.5))
        ctx.stroke(Path(ellipseIn: rect), with: .color(color), style: StrokeStyle(lineWidth: width))
    }
    private func drawArrow(in ctx: inout GraphicsContext, from: CGPoint?, to: CGPoint?, fromRadius: CGFloat, toRadius: CGFloat, isStroke: Bool) {
        guard let a = from, let b = to else { return }
        let d = CGVector(dx: b.x - a.x, dy: b.y - a.y)
        let len = hypot(d.dx, d.dy)
        guard len > 0, isStroke || len > fromRadius + toRadius + 5 else { return }
        let u = CGVector(dx: d.dx / len, dy: d.dy / len)
        let start = isStroke ? a : CGPoint(x: a.x + u.dx * fromRadius, y: a.y + u.dy * fromRadius)
        let end = isStroke ? b : CGPoint(x: b.x - u.dx * toRadius, y: b.y - u.dy * toRadius)
        var line = Path(); line.move(to: start); line.addLine(to: end)
        ctx.stroke(line, with: .color(EditorColor.thumbShadow), style: StrokeStyle(lineWidth: EditorMetrics.sliderTrackHeight, lineCap: .round))
        ctx.stroke(line, with: .color(EditorColor.thumbBackground), style: StrokeStyle(lineWidth: EditorMetrics.hairlineWidth, lineCap: .round))
        let headLen = min(len - fromRadius - toRadius, Spacing.s - Spacing.xxs)
        guard headLen > 0 else { return }
        let n = CGVector(dx: -u.dy, dy: u.dx)
        var tri = Path(); tri.move(to: end)
        tri.addLine(to: CGPoint(x: end.x - u.dx * headLen + n.dx * headLen / 2, y: end.y - u.dy * headLen + n.dy * headLen / 2))
        tri.addLine(to: CGPoint(x: end.x - u.dx * headLen - n.dx * headLen / 2, y: end.y - u.dy * headLen - n.dy * headLen / 2))
        tri.closeSubpath()
        ctx.fill(tri, with: .color(EditorColor.thumbBackground))
    }
    private func hitSpot(at point: CGPoint, map: AffineMap) -> (index: Int, grab: HealGrab)? {
        let shown = spots.indices.map { spotShown(index: $0) }
        let radii = spots.map { store.screenRadius($0.radius, imageRect: imageRect) }
        return HealOverlayMath.hitSpot(at: point, map: map, spots: spots,
                                       selectedIndex: store.healState.selectedIndex,
                                       shown: shown, screenRadii: radii)
    }
    private func hoveredSpot(at point: CGPoint, map: AffineMap) -> (index: Int, grab: HealGrab)? {
        guard dragMode == nil, !spacePanning, imageRect.contains(point) else { return nil }
        return hitSpot(at: point, map: map)
    }
    private func hoveredSpot(geos: [SpotGeo?]) -> (index: Int, grab: HealGrab)? {
        guard dragMode == nil, !spacePanning, let hoverPoint, imageRect.contains(hoverPoint) else { return nil }
        return HealOverlayMath.hitSpot(at: hoverPoint, geos: geos, spots: spots,
                                       selectedIndex: store.healState.selectedIndex)
    }
    private func drawHoverRing(hovered: (index: Int, grab: HealGrab)?, in ctx: inout GraphicsContext) {
        guard dragMode == nil, !spacePanning, hovered == nil, let hoverPoint, imageRect.contains(hoverPoint) else { return }
        ring(center: hoverPoint, radius: brushScreenRadius, color: EditorColor.thumbBackground.opacity(0.78), width: EditorMetrics.hairlineWidth, in: &ctx)
    }
    private func updateCursor(at point: CGPoint) {
        if dragMode != nil { NSCursor.openHand.set(); return }
        guard imageRect.contains(point) else { NSCursor.arrow.set(); return }
        let map = resolvedAffine()
        switch hoveredSpot(at: point, map: map)?.grab {
        case .rim: NSCursor.frameResize(position: .topRight, directions: .all).set()
        case .spot, .source: NSCursor.openHand.set()
        case nil: NSCursor.crosshair.set()
        }
    }

    private var dragGesture: some Gesture { // place, paint, move, resize
        DragGesture(minimumDistance: 0)
            .onChanged { value in
                if dragMode == nil && !spacePanning { beginDrag(at: value.startLocation) }
                updateDrag(location: value.location)
            }
            .onEnded { _ in endDrag() }
    }
    private func beginDrag(at start: CGPoint) {
        dragStartScreen = start
        dragMoved = false
        let map = resolvedAffine()
        if let hit = hitSpot(at: start, map: map) {
            store.healSelectSpot(at: hit.index)
            workingSpot = spots[hit.index]
            switch hit.grab {
            case .rim: dragMode = .resizing(index: hit.index)
            case .spot, .source:
                let uv = hit.grab == .spot ? spots[hit.index].at : spots[hit.index].from
                let center = map.point(HealSpotGeometry.point(uv))
                dragMode = .moving(index: hit.index, grab: hit.grab,
                                   offset: HealOverlayMath.grabOffset(center: center, start: start))
            }
            return
        }
        guard imageRect.contains(start) else { return }
        guard let first = sourceUV(at: start) else { return }
        dragMode = .painting
        paintPoints = [first]
        lastPaintScreen = start
    }
    private func updateDrag(location: CGPoint) {
        guard let mode = dragMode, let start = dragStartScreen else { return }
        if HealOverlayMath.draggedPastClickSlop(start: start, location: location) { dragMoved = true }
        switch mode {
        case .painting:
            let clamped = HealSpotGeometry.clamped(location, to: imageRect)
            if HealOverlayMath.paintReachedStep(clamped: clamped, last: lastPaintScreen, brushRadius: brushScreenRadius),
               let next = sourceUV(at: clamped) {
                paintPoints.append(next)
                lastPaintScreen = clamped
            }
        case .moving(let index, let grab, let offset):
            guard let current = workingSpot, spots.indices.contains(index),
                  current.at.count >= 2, current.from.count >= 2,
                  let target = sourceUV(at: CGPoint(x: location.x + offset.x, y: location.y + offset.y)) else { return }
            workingSpot = HealOverlayMath.movedSpot(current, grab: grab, to: target)
        case .resizing(let index):
            guard var spot = workingSpot, spots.indices.contains(index), radiusScale > 0 else { return }
            let center = resolvedAffine().point(HealSpotGeometry.point(spot.at))
            guard let radius = HealOverlayMath.resizedRadius(location: location, center: center, radiusScale: radiusScale) else { return }
            spot.radius = radius
            workingSpot = spot
            store.healState.radius = spot.radius
        }
    }
    private func endDrag() {
        defer { dragMode = nil; workingSpot = nil; paintPoints = []; lastPaintScreen = nil; dragStartScreen = nil; dragMoved = false }
        switch dragMode {
        case .painting:
            let points = HealOverlayMath.placementPoints(paintPoints, moved: dragMoved)
            if !points.isEmpty {
                store.healPlaceSpot(points: points, rect: imageRect)
            }
        case .moving(let index, _, _), .resizing(let index):
            if let spot = workingSpot, spots.indices.contains(index) { store.updateHealSpot(spot, at: index) }
        case nil: break
        }
    }
}

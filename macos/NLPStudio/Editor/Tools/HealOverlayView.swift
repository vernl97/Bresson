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

    private enum Grab { case spot, source, rim }
    private enum DragMode { case painting, moving(index: Int, grab: Grab, offset: CGPoint), resizing(index: Int) }

    /// Affine UV-to-screen map sampled from the Rust canvas map.
    private struct AffineMap: Equatable {
        let origin: CGPoint
        let xAxis: CGPoint
        let yAxis: CGPoint

        static let identity = AffineMap(
            origin: .zero,
            xAxis: CGPoint(x: 1, y: 0),
            yAxis: CGPoint(x: 0, y: 1)
        )

        func point(_ uv: CGPoint) -> CGPoint {
            CGPoint(
                x: origin.x + uv.x * xAxis.x + uv.y * yAxis.x,
                y: origin.y + uv.x * xAxis.y + uv.y * yAxis.y
            )
        }
    }

    private struct GeometryKey: Equatable {
        let imageRect: CGRect
        let frameIndex: Int
        let framePath: String
        let sourceSize: [Int]?
        let crop: [Float]
        let straighten: Float
        let rotation: UInt8
        let flipH: Bool
    }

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
    @State private var spaceMonitor: Any?

    private static let rimGrab: CGFloat = 5 // Rust RIM_GRAB
    private static let clickSlop: CGFloat = 4 // Rust CLICK_SLOP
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
        .onAppear {
            spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { event in
                if event.keyCode == 49 {
                    let held = event.type == .keyDown
                    if isSpaceHeld != held { isSpaceHeld = held }
                }
                return event
            }
        }
        .onDisappear {
            if let spaceMonitor { NSEvent.removeMonitor(spaceMonitor) }
            spaceMonitor = nil
            if isSpaceHeld { isSpaceHeld = false }
        }
        .accessibilityIdentifier("heal-overlay")
    }
    // Mapping: spot UVs stay in wire [Float] form until mapped to screen
    private func pair(_ p: CGPoint) -> [Float] { [Float(p.x), Float(p.y)] }
    private func point(_ pair: [Float]) -> CGPoint {
        guard pair.count >= 2 else { return .zero }
        return CGPoint(x: Double(pair[0]), y: Double(pair[1]))
    }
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
    private func screen(_ uv: CGPoint, map: AffineMap) -> CGPoint { map.point(uv) }
    /// Spots are stored in source-image UV, not display UV: with a crop,
    /// straighten or turn the two differ, so placing and moving must go
    /// through the session's canvas map.
    private func sourceUV(at p: CGPoint) -> CGPoint? {
        guard imageRect.width > 0, imageRect.height > 0 else { return nil }
        let clamped = CGPoint(x: min(max(p.x, imageRect.minX), imageRect.maxX),
                              y: min(max(p.y, imageRect.minY), imageRect.maxY))
        guard let uv = store.canvasToUV(point: clamped, imageRect: imageRect),
              uv.count >= 2 else { return nil }
        return CGPoint(x: CGFloat(uv[0]), y: CGFloat(uv[1]))
    }
    private func spotUVs(_ spot: WireHealSpot) -> [[Float]] {
        guard spot.at.count >= 2 else { return [] }
        return spot.path.isEmpty ? [spot.at]
            : spot.path.compactMap { $0.count >= 2 ? [$0[0] + spot.at[0], $0[1] + spot.at[1]] : nil }
    }
    private func spotPoints(_ spot: WireHealSpot, map: AffineMap) -> [CGPoint] {
        spotUVs(spot).map { screen(point($0), map: map) }
    }
    private func sourcePoints(_ spot: WireHealSpot, map: AffineMap) -> [CGPoint] {
        guard spot.at.count >= 2, spot.from.count >= 2 else { return [] }
        let d = [spot.from[0] - spot.at[0], spot.from[1] - spot.at[1]]
        return spotUVs(spot).map { screen(point([ $0[0] + d[0], $0[1] + d[1] ]), map: map) }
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
    private struct SpotGeo {
        let points: [CGPoint]
        let source: [CGPoint]
        let radius: CGFloat
    }
    private func draw(in ctx: inout GraphicsContext) {
        let selected = store.healState.selectedIndex
        let map = resolvedAffine()
        var geos = [SpotGeo?](repeating: nil, count: spots.count)
        for index in spots.indices where spotShown(index: index) {
            let spot = drawnSpot(at: index)
            geos[index] = SpotGeo(
                points: spotPoints(spot, map: map),
                source: index == selected ? sourcePoints(spot, map: map) : [],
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
    private func hoveredSpot(at point: CGPoint, map: AffineMap) -> (index: Int, grab: Grab)? {
        guard dragMode == nil, !spacePanning, imageRect.contains(point) else { return nil }
        return hitSpot(at: point, map: map)
    }
    private func hoveredSpot(geos: [SpotGeo?]) -> (index: Int, grab: Grab)? {
        guard dragMode == nil, !spacePanning, let hoverPoint, imageRect.contains(hoverPoint) else { return nil }
        return hitSpot(at: hoverPoint, geos: geos)
    }
    private func drawHoverRing(hovered: (index: Int, grab: Grab)?, in ctx: inout GraphicsContext) {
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
    private func shapeDistance(_ pts: [CGPoint], to pos: CGPoint) -> CGFloat { // Rust `hit_spot`
        guard let first = pts.first else { return CGFloat.infinity }
        if pts.count < 2 { return hypot(pos.x - first.x, pos.y - first.y) }
        var best = CGFloat.infinity
        var prev = first
        for next in pts.dropFirst() {
            let d = segmentDistance(pos, prev, next)
            if d < best { best = d }
            prev = next
        }
        return best
    }
    private func segmentDistance(_ p: CGPoint, _ a: CGPoint, _ b: CGPoint) -> CGFloat {
        let abx = b.x - a.x, aby = b.y - a.y
        let lenSq = abx * abx + aby * aby
        let t: CGFloat = lenSq > 0 ? min(max(((p.x - a.x) * abx + (p.y - a.y) * aby) / lenSq, 0), 1) : 0
        return hypot(p.x - (a.x + abx * t), p.y - (a.y + aby * t))
    }
    private func hitSpot(at pos: CGPoint, map: AffineMap) -> (index: Int, grab: Grab)? {
        if let selected = store.healState.selectedIndex, spots.indices.contains(selected), spotShown(index: selected) {
            let r = store.screenRadius(spots[selected].radius, imageRect: imageRect)
            if shapeDistance(sourcePoints(spots[selected], map: map), to: pos) <= max(r, 6) { return (selected, .source) }
        }
        for index in spots.indices.reversed() where spotShown(index: index) {
            let spot = spots[index]
            let r = store.screenRadius(spot.radius, imageRect: imageRect)
            if spot.path.count > 1 {
                if shapeDistance(spotPoints(spot, map: map), to: pos) < max(r, 4) { return (index, .spot) }
            } else {
                let center = screen(point(spot.at), map: map)
                let d = hypot(pos.x - center.x, pos.y - center.y)
                if abs(d - r) <= Self.rimGrab { return (index, .rim) }
                if d < r { return (index, .spot) }
            }
        }
        return nil
    }
    private func hitSpot(at pos: CGPoint, geos: [SpotGeo?]) -> (index: Int, grab: Grab)? {
        if let selected = store.healState.selectedIndex, spots.indices.contains(selected), let geo = geos[selected] {
            if shapeDistance(geo.source, to: pos) <= max(geo.radius, 6) { return (selected, .source) }
        }
        for index in spots.indices.reversed() {
            guard let geo = geos[index] else { continue }
            let spot = spots[index]
            let r = geo.radius
            if spot.path.count > 1 {
                if shapeDistance(geo.points, to: pos) < max(r, 4) { return (index, .spot) }
            } else {
                let center = geo.points.first ?? .zero
                let d = hypot(pos.x - center.x, pos.y - center.y)
                if abs(d - r) <= Self.rimGrab { return (index, .rim) }
                if d < r { return (index, .spot) }
            }
        }
        return nil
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
                let center = screen(point(hit.grab == .spot ? spots[hit.index].at : spots[hit.index].from), map: map)
                dragMode = .moving(index: hit.index, grab: hit.grab, offset: CGPoint(x: center.x - start.x, y: center.y - start.y))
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
        if hypot(location.x - start.x, location.y - start.y) > Self.clickSlop { dragMoved = true }
        switch mode {
        case .painting:
            let clamped = CGPoint(x: min(max(location.x, imageRect.minX), imageRect.maxX),
                                  y: min(max(location.y, imageRect.minY), imageRect.maxY))
            if let last = lastPaintScreen, hypot(clamped.x - last.x, clamped.y - last.y) >= max(brushScreenRadius / 3, 2),
               let next = sourceUV(at: clamped) {
                paintPoints.append(next)
                lastPaintScreen = clamped
            }
        case .moving(let index, let grab, let offset):
            guard var spot = workingSpot, spots.indices.contains(index), spot.at.count >= 2, spot.from.count >= 2,
                  let target = sourceUV(at: CGPoint(x: location.x + offset.x, y: location.y + offset.y)) else { return }
            if grab == .spot {
                let delta = [Float(target.x) - spot.at[0], Float(target.y) - spot.at[1]]
                spot.at = pair(target)
                spot.from = [spot.from[0] + delta[0], spot.from[1] + delta[1]]
            } else {
                spot.from = pair(target)
            }
            workingSpot = spot
        case .resizing(let index):
            guard var spot = workingSpot, spots.indices.contains(index), radiusScale > 0 else { return }
            let center = screen(point(spot.at), map: resolvedAffine())
            let d = hypot(location.x - center.x, location.y - center.y)
            spot.radius = Float(min(max(CGFloat(d / radiusScale), CGFloat(HealToolState.minRadius)), CGFloat(HealToolState.maxRadius)))
            workingSpot = spot
            store.healState.radius = spot.radius
        }
    }
    private func endDrag() {
        defer { dragMode = nil; workingSpot = nil; paintPoints = []; lastPaintScreen = nil; dragStartScreen = nil; dragMoved = false }
        switch dragMode {
        case .painting:
            let points = (dragMoved && paintPoints.count > 1) ? paintPoints : Array(paintPoints.prefix(1))
            if !points.isEmpty {
                store.healPlaceSpot(points: points, rect: imageRect)
            }
        case .moving(let index, _, _), .resizing(let index):
            if let spot = workingSpot, spots.indices.contains(index) { store.updateHealSpot(spot, at: index) }
        case nil: break
        }
    }
}

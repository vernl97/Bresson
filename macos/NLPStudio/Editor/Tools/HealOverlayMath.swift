import CoreGraphics
import Foundation

/// Pure hit-testing and drag math for the heal overlay, mirroring Rust
/// `heal/interact.rs`.
enum HealOverlayMath {
    static let rimGrab: CGFloat = 5 // Rust RIM_GRAB
    static let clickSlop: CGFloat = 4 // Rust CLICK_SLOP

    // MARK: - Shape hit testing

    static func shapeDistance(_ pts: [CGPoint], to pos: CGPoint) -> CGFloat { // Rust `hit_spot`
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

    static func segmentDistance(_ p: CGPoint, _ a: CGPoint, _ b: CGPoint) -> CGFloat {
        let abx = b.x - a.x, aby = b.y - a.y
        let lenSq = abx * abx + aby * aby
        let t: CGFloat = lenSq > 0 ? min(max(((p.x - a.x) * abx + (p.y - a.y) * aby) / lenSq, 0), 1) : 0
        return hypot(p.x - (a.x + abx * t), p.y - (a.y + aby * t))
    }

    static func hitSpot(
        at pos: CGPoint,
        map: AffineMap,
        spots: [WireHealSpot],
        selectedIndex: Int?,
        shown: [Bool],
        screenRadii: [CGFloat]
    ) -> (index: Int, grab: HealGrab)? {
        if let selected = selectedIndex, spots.indices.contains(selected), shown[selected] {
            let r = screenRadii[selected]
            if shapeDistance(HealSpotGeometry.sourcePoints(spots[selected], map: map), to: pos) <= max(r, 6) {
                return (selected, .source)
            }
        }
        for index in spots.indices.reversed() where shown[index] {
            let spot = spots[index]
            let r = screenRadii[index]
            if spot.path.count > 1 {
                if shapeDistance(HealSpotGeometry.points(spot, map: map), to: pos) < max(r, 4) { return (index, .spot) }
            } else {
                let center = map.point(HealSpotGeometry.point(spot.at))
                let d = hypot(pos.x - center.x, pos.y - center.y)
                if abs(d - r) <= rimGrab { return (index, .rim) }
                if d < r { return (index, .spot) }
            }
        }
        return nil
    }

    static func hitSpot(
        at pos: CGPoint,
        geos: [SpotGeo?],
        spots: [WireHealSpot],
        selectedIndex: Int?
    ) -> (index: Int, grab: HealGrab)? {
        if let selected = selectedIndex, spots.indices.contains(selected), let geo = geos[selected] {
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
                if abs(d - r) <= rimGrab { return (index, .rim) }
                if d < r { return (index, .spot) }
            }
        }
        return nil
    }

    // MARK: - Drag / place math

    /// Offset that keeps the grabbed spot center under the pointer.
    static func grabOffset(center: CGPoint, start: CGPoint) -> CGPoint {
        CGPoint(x: center.x - start.x, y: center.y - start.y)
    }

    /// Dragging the spot shifts source and destination together; dragging
    /// the source only moves the source.
    static func movedSpot(_ spot: WireHealSpot, grab: HealGrab, to target: CGPoint) -> WireHealSpot {
        var spot = spot
        if grab == .spot {
            let delta = [Float(target.x) - spot.at[0], Float(target.y) - spot.at[1]]
            spot.at = HealSpotGeometry.pair(target)
            spot.from = [spot.from[0] + delta[0], spot.from[1] + delta[1]]
        } else {
            spot.from = HealSpotGeometry.pair(target)
        }
        return spot
    }

    static func resizedRadius(location: CGPoint, center: CGPoint, radiusScale: CGFloat) -> Float? {
        guard radiusScale > 0 else { return nil }
        let d = hypot(location.x - center.x, location.y - center.y)
        return Float(min(max(CGFloat(d / radiusScale), CGFloat(HealToolState.minRadius)), CGFloat(HealToolState.maxRadius)))
    }

    static func paintReachedStep(clamped: CGPoint, last: CGPoint?, brushRadius: CGFloat) -> Bool {
        guard let last else { return false }
        return hypot(clamped.x - last.x, clamped.y - last.y) >= max(brushRadius / 3, 2)
    }

    static func draggedPastClickSlop(start: CGPoint, location: CGPoint) -> Bool {
        hypot(location.x - start.x, location.y - start.y) > clickSlop
    }

    /// A click is a single place point; a real drag keeps the painted path.
    static func placementPoints(_ points: [CGPoint], moved: Bool) -> [CGPoint] {
        (moved && points.count > 1) ? points : Array(points.prefix(1))
    }
}

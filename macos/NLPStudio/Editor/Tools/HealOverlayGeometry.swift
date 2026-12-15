import CoreGraphics

/// Affine UV-to-screen map sampled from the Rust canvas map.
struct AffineMap: Equatable {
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

/// Everything that can change the offline canvas map; the affine is
/// re-sampled only when this key changes.
struct GeometryKey: Equatable {
    let imageRect: CGRect
    let frameIndex: Int
    let framePath: String
    let sourceSize: [Int]?
    let crop: [Float]
    let straighten: Float
    let rotation: UInt8
    let flipH: Bool
}

/// What a pointer press grabs on a heal spot.
enum HealGrab: Equatable {
    case spot, source, rim
}

/// Screen-space geometry for one spot, computed once per draw pass.
struct SpotGeo: Equatable {
    let points: [CGPoint]
    let source: [CGPoint]
    let radius: CGFloat
}

/// Wire-to-geometry conversions for heal spots. Spots are stored in
/// source-image UV, not display UV.
enum HealSpotGeometry {
    static func pair(_ p: CGPoint) -> [Float] { [Float(p.x), Float(p.y)] }

    static func point(_ pair: [Float]) -> CGPoint {
        guard pair.count >= 2 else { return .zero }
        return CGPoint(x: Double(pair[0]), y: Double(pair[1]))
    }

    static func uvs(_ spot: WireHealSpot) -> [[Float]] {
        guard spot.at.count >= 2 else { return [] }
        return spot.path.isEmpty ? [spot.at]
            : spot.path.compactMap { $0.count >= 2 ? [$0[0] + spot.at[0], $0[1] + spot.at[1]] : nil }
    }

    static func points(_ spot: WireHealSpot, map: AffineMap) -> [CGPoint] {
        uvs(spot).map { map.point(point($0)) }
    }

    static func sourcePoints(_ spot: WireHealSpot, map: AffineMap) -> [CGPoint] {
        guard spot.at.count >= 2, spot.from.count >= 2 else { return [] }
        let d = [spot.from[0] - spot.at[0], spot.from[1] - spot.at[1]]
        return uvs(spot).map { map.point(point([$0[0] + d[0], $0[1] + d[1]])) }
    }

    static func clamped(_ point: CGPoint, to imageRect: CGRect) -> CGPoint {
        CGPoint(x: min(max(point.x, imageRect.minX), imageRect.maxX),
                y: min(max(point.y, imageRect.minY), imageRect.maxY))
    }
}

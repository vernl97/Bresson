import CoreGraphics

/// Geometry for keeping the photo still when the crop tool swaps the preview
/// between the cropped frame and the whole frame. Pure functions so the
/// transition can be unit-tested (see `CropViewportTests`).
enum CropViewport {
    /// Unit rect of the frame covered by crop insets `[left, top, right,
    /// bottom]`, or nil when the insets are not a usable crop.
    static func region(_ insets: [Float]) -> CGRect? {
        guard insets.count == 4 else { return nil }
        let left = CGFloat(insets[0]) / 100
        let top = CGFloat(insets[1]) / 100
        let right = CGFloat(insets[2]) / 100
        let bottom = CGFloat(insets[3]) / 100
        let width = 1 - left - right
        let height = 1 - top - bottom
        guard width > 0.01, height > 0.01 else { return nil }
        return CGRect(x: left, y: top, width: width, height: height)
    }

    /// Display rect of the new image that keeps the content previously on
    /// screen (`oldRect`, the old crop's region) at the same place and size.
    /// Works in both directions: entering the crop tool (crop → full frame)
    /// and leaving it (full frame → crop), because the old region is mapped
    /// onto the new one in unit space first.
    static func contentAnchoredRect(oldRect: CGRect, oldInsets: [Float], newInsets: [Float]) -> CGRect? {
        guard let old = region(oldInsets), let new = region(newInsets) else { return nil }
        let rel = CGRect(
            x: (old.minX - new.minX) / new.width,
            y: (old.minY - new.minY) / new.height,
            width: old.width / new.width,
            height: old.height / new.height)
        guard rel.width > 0.01, rel.height > 0.01 else { return nil }
        let size = CGSize(width: oldRect.width / rel.width, height: oldRect.height / rel.height)
        let origin = CGPoint(
            x: oldRect.minX - rel.minX * size.width,
            y: oldRect.minY - rel.minY * size.height)
        return CGRect(origin: origin, size: size)
    }
}

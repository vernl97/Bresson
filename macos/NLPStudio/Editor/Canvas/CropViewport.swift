import CoreGraphics

/// Pure canvas geometry: fitting the photo into the unobstructed area
/// (below the top toolbar, between the floating side panels), keeping a
/// zoomed-in photo at the same on-screen size when the fit area resizes
/// (window resize/fullscreen, panels showing/hiding), and keeping the
/// photo still when leaving the crop tool swaps the preview back to the
/// cropped frame. Unit-tested in `CropViewportTests`. Entering crop
/// does not anchor: pressing Crop snaps the photo to fit/centre instead.
enum CropViewport {
    /// Zoom at (or below) this is "fit": the photo is pinned to the
    /// centre of the fit rect and any pan is dropped.
    static let fitZoomTolerance: Double = 1.01

    /// Rect of a photo of `aspect` (w/h) fitted inside a canvas, centred in
    /// the area left after `leadingInset`/`trailingInset` (floating panels)
    /// and `topInset` (the window toolbar the full-bleed canvas extends
    /// under), with `margin` to spare on every side of that area. Without
    /// the top inset a height-filling portrait starts just `margin` below
    /// the window top and slides under the toolbar.
    static func fitRect(
        canvasSize: CGSize,
        leadingInset: CGFloat,
        trailingInset: CGFloat,
        topInset: CGFloat,
        aspect: CGFloat,
        margin: CGFloat
    ) -> CGRect {
        let visibleWidth = max(canvasSize.width - leadingInset - trailingInset, 1)
        let visibleHeight = max(canvasSize.height - topInset, 1)
        let availW = max(visibleWidth - margin * 2, 1)
        let availH = max(visibleHeight - margin * 2, 1)
        let fitSize: CGSize = availW / availH > aspect
            ? CGSize(width: availH * aspect, height: availH)
            : CGSize(width: availW, height: availW / aspect)
        return CGRect(
            x: leadingInset + (visibleWidth - fitSize.width) / 2,
            y: topInset + (visibleHeight - fitSize.height) / 2,
            width: fitSize.width,
            height: fitSize.height)
    }

    /// Zoom for a resized fit area that keeps a zoomed-in photo at the
    /// same on-screen size. Zoom is relative to fit, so without this a
    /// bigger window (fullscreen, a hidden panel) simply scales the
    /// photo up by the same factor and the cut-off parts stay cut off;
    /// with it the photo keeps its size and the larger canvas reveals
    /// more of it instead. At or below fit the zoom is left alone (the
    /// photo refits/scales with the canvas as before), and a photo that
    /// would now be smaller than fit settles at fit (1.0) rather than
    /// dropping below it just because the window grew.
    static func zoomPreservingAbsoluteSize(
        oldZoom: Double,
        oldFitSize: CGSize,
        newFitSize: CGSize
    ) -> Double {
        guard oldZoom > fitZoomTolerance, oldFitSize.width > 0, newFitSize.width > 0
        else { return oldZoom }
        // Fit sizes share one aspect, so the width ratio is the height ratio.
        let preserved = oldZoom * Double(oldFitSize.width / newFitSize.width)
        return min(max(preserved, 1.0), 8.0)
    }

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
    /// The canvas uses it when leaving the crop tool (full frame → crop);
    /// the old region is mapped onto the new one in unit space first.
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

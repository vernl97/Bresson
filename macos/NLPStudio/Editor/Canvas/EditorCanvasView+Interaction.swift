import SwiftUI

extension EditorCanvasView {
    func retryLoad() { store.send("open_editor", ["index": store.currentIndex, "retry_if_failed": true]) }

    /// Aspect of the preview the Metal view is drawing (the cropped/turned
    /// output, so it changes when the crop tool shows the whole frame).
    var imageAspect: CGFloat {
        guard let neg = store.metalNeg, neg.width > 0, neg.height > 0 else { return 3.0 / 2.0 }
        return CGFloat(neg.width) / CGFloat(neg.height)
    }

    var negSize: CGSize? {
        guard let neg = store.metalNeg else { return nil }
        return CGSize(width: CGFloat(neg.width), height: CGFloat(neg.height))
    }

    func fitRect(in size: CGSize, aspect: CGFloat) -> CGRect {
        CropViewport.fitRect(
            canvasSize: size,
            leadingInset: leadingInset,
            trailingInset: trailingInset,
            topInset: topInset,
            aspect: aspect,
            margin: Spacing.xl)
    }

    func imageRect(in size: CGSize) -> CGRect {
        let fit = fitRect(in: size, aspect: imageAspect)
        let pan = appliedPan
        let scaled = CGSize(width: fit.width * CGFloat(store.zoom), height: fit.height * CGFloat(store.zoom))
        let center = CGPoint(x: fit.midX + pan.width, y: fit.midY + pan.height)
        return CGRect(x: center.x - scaled.width / 2, y: center.y - scaled.height / 2, width: scaled.width, height: scaled.height)
    }

    /// When leaving the crop tool swaps the preview back from the whole
    /// frame to the cropped one, the fitted rect changes even though the
    /// photo itself did not. Re-derive zoom/pan so the content that was on
    /// screen stays exactly where and at the size it was: only the sidebar
    /// and the crop UI change, the photo does not jump. Rotations,
    /// straighten and frame changes still refit as before.
    ///
    /// Entering crop is the opposite: `enterCrop()` snaps the photo to the
    /// middle at 100% (fit), so anchoring must not run in that direction or
    /// it would undo the snap.
    func anchorAcrossCropSwitch(from old: CGSize?, to new: CGSize?, canvas: CGSize) {
        let path = store.editor?.frame.path
        let crop = currentPreviewCrop
        let cropTool = store.activeTool == .crop
        defer {
            shownFramePath = path
            shownCrop = crop
            shownCropTool = cropTool
        }
        guard let old, let new, old != new,
              old.width > 0, old.height > 0, new.width > 0, new.height > 0,
              path == shownFramePath,
              shownCropTool, !cropTool,
              crop != shownCrop else { return }
        let oldFit = fitRect(in: canvas, aspect: old.width / old.height)
        let oldWidth = oldFit.width * CGFloat(store.zoom)
        let oldHeight = oldFit.height * CGFloat(store.zoom)
        let oldRect = CGRect(
            x: oldFit.midX + appliedPan.width - oldWidth / 2,
            y: oldFit.midY + appliedPan.height - oldHeight / 2,
            width: oldWidth, height: oldHeight)
        guard let target = CropViewport.contentAnchoredRect(
            oldRect: oldRect, oldInsets: shownCrop, newInsets: crop) else { return }
        let newFit = fitRect(in: canvas, aspect: new.width / new.height)
        guard newFit.width > 0 else { return }
        let zoom = min(max(Double(target.width / newFit.width), 0.25), 8.0)
        if store.zoom != zoom { store.zoom = zoom }
        let pan = zoom > Self.fitZoomTolerance
            ? CGSize(width: target.midX - newFit.midX, height: target.midY - newFit.midY)
            : .zero
        if store.panOffset != pan { store.panOffset = pan }
    }

    /// The fit area changed size (window resized/fullscreen, a floating
    /// panel showed/hid): zoom is relative to fit, so re-derive it to keep
    /// a zoomed-in photo at the same on-screen size — the larger canvas
    /// then reveals more of the photo instead of scaling it up and leaving
    /// the same parts cut off. The pan offset (from the fit centre) is
    /// kept, so the photo's centre moves with the fit centre and more is
    /// revealed around the visible centre; only when the photo now fits
    /// (zoom back at fit) is the pan dropped and it recentres. A change of
    /// photo aspect is not a resize — crop switches, rotations and frame
    /// changes keep their existing handling — so it is skipped here.
    func preserveAbsoluteSizeAcrossFitChange(from oldFit: CGRect, to newFit: CGRect) {
        guard oldFit.width > 0, oldFit.height > 0, newFit.width > 0, newFit.height > 0,
              abs(oldFit.width / oldFit.height - newFit.width / newFit.height) < 0.001
        else { return }
        let newZoom = CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: store.zoom, oldFitSize: oldFit.size, newFitSize: newFit.size)
        guard newZoom != store.zoom else { return }
        store.zoom = newZoom
        if newZoom <= Self.fitZoomTolerance, store.panOffset != .zero { store.panOffset = .zero }
    }

    /// The crop the preview is currently rendered with: the crop tool shows
    /// the whole frame, everything else shows the committed crop.
    var currentPreviewCrop: [Float] {
        store.activeTool == .crop ? [0, 0, 0, 0] : store.settings.crop
    }

    /// The photo is pinned to the centre at fit and can be panned freely —
    /// unclamped, clear of the canvas edges like Pixelmator — as soon as it
    /// is zoomed in past fit.
    var appliedPan: CGSize {
        store.zoom > Self.fitZoomTolerance ? store.panOffset : .zero
    }

    var canPanPhoto: Bool {
        store.zoom > Self.fitZoomTolerance
    }

    func updateCursor(_ point: CGPoint?, rect: CGRect) {
        guard let point, rect.contains(point), rect.width > 0, rect.height > 0 else {
            if store.cursorUV != nil || store.readoutText != nil {
                store.cursorUV = nil
                store.clearReadout()
            }
            return
        }
        let u = Float((point.x - rect.minX) / rect.width)
        let v = Float((point.y - rect.minY) / rect.height)
        let uv = CGPoint(x: CGFloat(u), y: CGFloat(v))
        let cursorChanged = store.cursorUV != uv
        if cursorChanged { store.cursorUV = uv }
        if store.activeTool == .crop {
            if store.readoutText != nil { store.clearReadout() }
            return
        }
        guard cursorChanged || store.readoutText == nil else { return }
        store.updateReadout(u: u, v: v)
    }

    func handlePickClick(at point: CGPoint, rect: CGRect) {
        guard store.activeTool == .whiteBalance, rect.contains(point), rect.width > 0, rect.height > 0 else { return }
        store.handleEyedropperClick(u: Float((point.x - rect.minX) / rect.width),
                                     v: Float((point.y - rect.minY) / rect.height))
    }

    func applyZoom(factor: Double, around point: CGPoint, canvasSize: CGSize) {
        let oldZoom = store.zoom
        let newZoom = min(max(oldZoom * factor, 0.25), 8.0)
        guard oldZoom > 0, abs(newZoom - oldZoom) > 1e-6 else { return }
        let fit = fitRect(in: canvasSize, aspect: imageAspect)
        let pan = appliedPan
        let oldCenter = CGPoint(x: fit.midX + pan.width, y: fit.midY + pan.height)
        let k = CGFloat(newZoom / oldZoom)
        let newCenter = CGPoint(x: point.x - (point.x - oldCenter.x) * k, y: point.y - (point.y - oldCenter.y) * k)
        store.zoom = newZoom
        let newPan: CGSize
        if newZoom > Self.fitZoomTolerance {
            newPan = CGSize(width: newCenter.x - fit.midX, height: newCenter.y - fit.midY)
        } else {
            newPan = .zero
        }
        if store.panOffset != newPan { store.panOffset = newPan }
    }

    func handleScroll(dx: CGFloat, dy: CGFloat, isCommand: Bool, at point: CGPoint, canvasSize: CGSize) {
        if isCommand {
            applyZoom(factor: exp(Double(dy) * 0.008), around: point, canvasSize: canvasSize)
        } else {
            guard store.zoom > Self.fitZoomTolerance, dx != 0 || dy != 0 else { return }
            store.panOffset.width += dx
            store.panOffset.height += dy
        }
    }

    func toggleDoubleClickZoom(at point: CGPoint, canvasSize: CGSize) {
        guard store.activeTool == .adjust else { return }
        if store.zoom > 1.05 {
            store.setZoom(1, animated: !reduceMotion)
        } else {
            withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) {
                applyZoom(factor: 2.5 / store.zoom, around: point, canvasSize: canvasSize)
            }
        }
    }
}

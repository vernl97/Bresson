import CoreGraphics
@testable import NLPStudio
import XCTest

/// Canvas fit geometry (photo fitted below the top toolbar, between the
/// floating panels) and the anchoring that keeps the photo still when
/// leaving the crop tool swaps the preview back to the cropped frame.
/// (Entering crop snaps to fit/centre in `enterCrop()` instead.)
final class CropViewportTests: XCTestCase {
    func testFitKeepsTallPhotoBelowTopInset() {
        // Canvas 1000×800, 48pt toolbar on top, 24pt margin: a portrait
        // fills the height below the toolbar instead of starting 24pt
        // below the window top, under the toolbar.
        let rect = CropViewport.fitRect(
            canvasSize: CGSize(width: 1000, height: 800),
            leadingInset: 0, trailingInset: 0, topInset: 48,
            aspect: 0.5, margin: 24)
        XCTAssertEqual(rect.minY, 72, accuracy: 1e-9) // topInset + margin
        XCTAssertEqual(rect.maxY, 776, accuracy: 1e-9) // 800 - margin
        XCTAssertEqual(rect.midY, 424, accuracy: 1e-9) // centred below toolbar
        XCTAssertEqual(rect.height, 704, accuracy: 1e-9)
        XCTAssertEqual(rect.width, 352, accuracy: 1e-9)
        XCTAssertEqual(rect.midX, 500, accuracy: 1e-9)
    }

    func testFitCentresWidePhotoBelowTopInset() {
        let rect = CropViewport.fitRect(
            canvasSize: CGSize(width: 1000, height: 800),
            leadingInset: 0, trailingInset: 0, topInset: 48,
            aspect: 3, margin: 24)
        XCTAssertEqual(rect.width, 952, accuracy: 1e-9)
        XCTAssertEqual(rect.minX, 24, accuracy: 1e-9)
        XCTAssertEqual(rect.midY, 424, accuracy: 1e-9)
        XCTAssertGreaterThanOrEqual(rect.minY, 48)
    }

    func testFitWithoutTopInsetCentresInFullCanvas() {
        // Document-tabs layout: the strip above the canvas already sits
        // below the toolbar, so topInset is 0 and fit uses the full height.
        let rect = CropViewport.fitRect(
            canvasSize: CGSize(width: 1000, height: 800),
            leadingInset: 100, trailingInset: 200, topInset: 0,
            aspect: 0.5, margin: 24)
        XCTAssertEqual(rect.minY, 24, accuracy: 1e-9)
        XCTAssertEqual(rect.maxY, 776, accuracy: 1e-9)
        XCTAssertEqual(rect.midX, 100 + 700 / 2, accuracy: 1e-9)
    }

    func testRegionFromInsets() {
        let region = CropViewport.region([10, 20, 30, 40])
        XCTAssertEqual(region?.minX ?? -1, 0.10, accuracy: 1e-9)
        XCTAssertEqual(region?.minY ?? -1, 0.20, accuracy: 1e-9)
        XCTAssertEqual(region?.width ?? -1, 0.60, accuracy: 1e-9)
        XCTAssertEqual(region?.height ?? -1, 0.40, accuracy: 1e-9)
    }

    func testRegionRejectsBadInsets() {
        XCTAssertNil(CropViewport.region([0, 0, 0]))
        XCTAssertNil(CropViewport.region([50, 0, 50, 0]))
    }

    func testCropRegionExpandsToFullFrameInPlace() {
        // Pure geometry (the inverse mapping): a 800×600 cropped preview
        // inside a 1000×600 full frame:
        // 10 % off each side.
        let cropped = CGRect(x: 100, y: 50, width: 800, height: 600)
        guard let full = CropViewport.contentAnchoredRect(
            oldRect: cropped, oldInsets: [10, 0, 10, 0], newInsets: [0, 0, 0, 0])
        else { return XCTFail("expected an anchored rect") }
        XCTAssertEqual(full.minX, 0, accuracy: 1e-9)
        XCTAssertEqual(full.minY, 50, accuracy: 1e-9)
        XCTAssertEqual(full.width, 1000, accuracy: 1e-9)
        XCTAssertEqual(full.height, 600, accuracy: 1e-9)
        // The old crop's region of the full rect is exactly the old rect.
        XCTAssertEqual(full.minX + 0.1 * full.width, cropped.minX, accuracy: 1e-9)
        XCTAssertEqual(0.8 * full.width, cropped.width, accuracy: 1e-9)
    }

    func testLeavingCropKeepsTheVisibleContentInPlace() {
        // The inverse: the full-frame view is folded back onto the crop.
        let full = CGRect(x: 0, y: 50, width: 1000, height: 600)
        guard let cropped = CropViewport.contentAnchoredRect(
            oldRect: full, oldInsets: [0, 0, 0, 0], newInsets: [10, 0, 10, 0])
        else { return XCTFail("expected an anchored rect") }
        XCTAssertEqual(cropped.minX, 100, accuracy: 1e-9)
        XCTAssertEqual(cropped.minY, 50, accuracy: 1e-9)
        XCTAssertEqual(cropped.width, 800, accuracy: 1e-9)
        XCTAssertEqual(cropped.height, 600, accuracy: 1e-9)
    }

    func testRoundTripIsTheIdentity() {
        let full = CGRect(x: -40, y: 12, width: 1200, height: 780)
        let insets: [Float] = [7, 3, 12, 5]
        guard let cropped = CropViewport.contentAnchoredRect(
            oldRect: full, oldInsets: [0, 0, 0, 0], newInsets: insets),
            let back = CropViewport.contentAnchoredRect(
                oldRect: cropped, oldInsets: insets, newInsets: [0, 0, 0, 0])
        else { return XCTFail("expected an anchored rect") }
        XCTAssertEqual(back.minX, full.minX, accuracy: 1e-9)
        XCTAssertEqual(back.minY, full.minY, accuracy: 1e-9)
        XCTAssertEqual(back.width, full.width, accuracy: 1e-9)
        XCTAssertEqual(back.height, full.height, accuracy: 1e-9)
    }

    // MARK: - Resize while zoomed in

    func testResizeKeepsAbsoluteSizeWhenZoomedIn() {
        // Fit doubles (window grew) at 300% of fit: zoom halves so the
        // photo stays 1200pt wide on screen and more of it is revealed,
        // instead of scaling up to 2400pt with the same parts cut off.
        let grown = CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 3, oldFitSize: CGSize(width: 400, height: 300),
            newFitSize: CGSize(width: 800, height: 600))
        XCTAssertEqual(grown, 1.5, accuracy: 1e-9)
        XCTAssertEqual(800 * grown, 1200, accuracy: 1e-9) // unchanged on-screen width

        // Shrinking the window is symmetric: the photo keeps its size
        // and more of it is cut off, rather than shrinking with the fit.
        let shrunk = CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 2, oldFitSize: CGSize(width: 800, height: 600),
            newFitSize: CGSize(width: 400, height: 300))
        XCTAssertEqual(shrunk, 4, accuracy: 1e-9)
        XCTAssertEqual(400 * shrunk, 1600, accuracy: 1e-9)
    }

    func testFullscreenFitKeepsAbsoluteSize() {
        // The reported case, through the real fit geometry: zoomed to
        // 300% in a 1000×800 window (top toolbar + 24pt margin), then
        // the window doubles to fullscreen. The relative zoom must drop
        // so the photo's on-screen size is unchanged — the extra canvas
        // shows more of the photo instead of a scaled-up crop of it.
        let smallFit = CropViewport.fitRect(
            canvasSize: CGSize(width: 1000, height: 800),
            leadingInset: 0, trailingInset: 0, topInset: 48,
            aspect: 1.5, margin: 24)
        let hugeFit = CropViewport.fitRect(
            canvasSize: CGSize(width: 2000, height: 1600),
            leadingInset: 0, trailingInset: 0, topInset: 48,
            aspect: 1.5, margin: 24)
        let zoom = CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 3, oldFitSize: smallFit.size, newFitSize: hugeFit.size)
        XCTAssertLessThan(zoom, 3)
        XCTAssertGreaterThan(zoom, CropViewport.fitZoomTolerance) // still zoomed in
        XCTAssertEqual(hugeFit.width * CGFloat(zoom), smallFit.width * 3, accuracy: 1e-6)
    }

    func testResizeSettlesAtFitWhenWindowOutgrowsPhoto() {
        // The window grew past the point where the zoomed photo fits:
        // settle at fit (1.0) instead of dropping below it.
        let zoom = CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 1.5, oldFitSize: CGSize(width: 400, height: 300),
            newFitSize: CGSize(width: 1600, height: 1200))
        XCTAssertEqual(zoom, 1.0, accuracy: 1e-9)
    }

    func testResizeLeavesFitAndZoomedOutAlone() {
        // At (or below) fit the photo scales/refits with the canvas.
        for zoom in [1.0, CropViewport.fitZoomTolerance, 0.5] {
            XCTAssertEqual(CropViewport.zoomPreservingAbsoluteSize(
                oldZoom: zoom, oldFitSize: CGSize(width: 400, height: 300),
                newFitSize: CGSize(width: 800, height: 600)), zoom, accuracy: 1e-9)
            XCTAssertEqual(CropViewport.zoomPreservingAbsoluteSize(
                oldZoom: zoom, oldFitSize: CGSize(width: 800, height: 600),
                newFitSize: CGSize(width: 400, height: 300)), zoom, accuracy: 1e-9)
        }
        // Unchanged fit size, unusable sizes, and the 8× ceiling.
        XCTAssertEqual(CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 2, oldFitSize: CGSize(width: 400, height: 300),
            newFitSize: CGSize(width: 400, height: 300)), 2, accuracy: 1e-9)
        XCTAssertEqual(CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 2, oldFitSize: CGSize(width: 400, height: 300),
            newFitSize: .zero), 2, accuracy: 1e-9)
        XCTAssertEqual(CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: 6, oldFitSize: CGSize(width: 800, height: 600),
            newFitSize: CGSize(width: 200, height: 150)), 8, accuracy: 1e-9)
    }
}

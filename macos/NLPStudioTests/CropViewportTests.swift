import CoreGraphics
@testable import NLPStudio
import XCTest

/// Geometry that keeps the photo still when the crop tool swaps the preview
/// between the cropped frame and the whole frame.
final class CropViewportTests: XCTestCase {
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

    func testEnteringCropKeepsTheCropContentInPlace() {
        // A 800×600 cropped preview inside a 1000×600 pre-crop frame:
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
}

import Foundation
@testable import NLPStudio
import XCTest

/// Roll zoom steps must move exactly one frame per row per step,
/// whatever thumb size / window width the step starts from.
@MainActor
final class RollZoomStepTests: XCTestCase {
    private func makeStore(width: CGFloat) -> EditorStore {
        let store = EditorStore(preview: true)
        store.setRollGridWidth(width)
        return store
    }

    func testEachStepChangesColumnsByOne() {
        let store = makeStore(width: 1600)
        store.setRollColumns(6)
        XCTAssertEqual(store.rollColumnCount, 6)

        store.stepRollZoom(zoomIn: true)
        XCTAssertEqual(store.rollColumnCount, 5)
        store.stepRollZoom(zoomIn: true)
        XCTAssertEqual(store.rollColumnCount, 4)
        store.stepRollZoom(zoomIn: false)
        XCTAssertEqual(store.rollColumnCount, 5)
        store.stepRollZoom(zoomIn: false)
        XCTAssertEqual(store.rollColumnCount, 6)
    }

    func testStepFromArbitraryThumbSizeLandsOneRowAway() {
        let store = makeStore(width: 1600)
        store.setThumbSize(200) // mid-range: floor(1576 / 216) = 7 per row
        XCTAssertEqual(store.rollColumnCount, 7)

        store.stepRollZoom(zoomIn: true)
        XCTAssertEqual(store.rollColumnCount, 6)
        store.stepRollZoom(zoomIn: false)
        XCTAssertEqual(store.rollColumnCount, 7)
    }

    func testStepsStopAtRowBounds() {
        let store = makeStore(width: 1600)
        store.setRollColumns(3)
        store.stepRollZoom(zoomIn: true)
        XCTAssertEqual(store.rollColumnCount, 3)

        store.setRollColumns(9)
        XCTAssertEqual(store.rollColumnCount, 9)
        store.stepRollZoom(zoomIn: false)
        XCTAssertEqual(store.rollColumnCount, 9)
    }

    func testNarrowWindowCapsRowsAt110ptFloor() {
        let store = makeStore(width: 800)
        XCTAssertEqual(store.maxRollColumnCount, 6) // floor(776 / 126)

        store.setRollColumns(9) // clamps to the feasible densest row
        XCTAssertEqual(store.rollColumnCount, 6)
        store.stepRollZoom(zoomIn: true)
        XCTAssertEqual(store.rollColumnCount, 5)
    }
}

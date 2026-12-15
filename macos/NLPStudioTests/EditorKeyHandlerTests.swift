import Foundation
@testable import NLPStudio
import XCTest

/// Editor arrow keys: ↑/↓ step to the previous/next frame only while
/// the filmstrip is open; ←/→ never step frames. While cropping, all
/// arrows pass through to the crop controls.
@MainActor
final class EditorKeyHandlerTests: XCTestCase {
    private func delta(
        _ keyCode: UInt16, filmstripVisible: Bool = true, cropping: Bool = false
    ) -> Int? {
        EditorKeyHandler.frameStepDelta(
            keyCode: keyCode, filmstripVisible: filmstripVisible, isCropping: cropping)
    }

    func testUpDownStepFramesWhenFilmstripOpen() {
        XCTAssertEqual(delta(126), -1) // ↑
        XCTAssertEqual(delta(125), 1) // ↓
    }

    func testUpDownPassThroughWhenFilmstripClosed() {
        XCTAssertNil(delta(126, filmstripVisible: false))
        XCTAssertNil(delta(125, filmstripVisible: false))
    }

    func testLeftRightNeverStepFrames() {
        XCTAssertNil(delta(123)) // ←
        XCTAssertNil(delta(124)) // →
        XCTAssertNil(delta(123, filmstripVisible: false))
        XCTAssertNil(delta(124, filmstripVisible: false))
        XCTAssertNil(delta(123, cropping: true))
        XCTAssertNil(delta(124, cropping: true))
    }

    func testArrowsPassThroughWhileCropping() {
        XCTAssertNil(delta(126, cropping: true))
        XCTAssertNil(delta(125, cropping: true))
    }

    func testOtherKeysDoNotStep() {
        XCTAssertNil(delta(53)) // Esc
        XCTAssertNil(delta(36)) // Return
        XCTAssertNil(delta(0)) // A
    }

    func testFilmstripVisibilityMatchesShellCondition() {
        let store = EditorStore(preview: true)
        XCTAssertFalse(store.isFilmstripVisible)

        store.showFilmstrip = true
        XCTAssertFalse(store.isFilmstripVisible) // no roll frames yet

        store.hasRollFrames = true
        XCTAssertTrue(store.isFilmstripVisible)

        store.showFilmstrip = false
        XCTAssertFalse(store.isFilmstripVisible)
    }
}

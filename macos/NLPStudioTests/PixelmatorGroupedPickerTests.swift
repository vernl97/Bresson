import AppKit
import SwiftUI
import XCTest
@testable import NLPStudio

/// Native grouped dropdown: section headers, separators, selected checkmark
/// and choosing an item update the bound selection.
final class PixelmatorGroupedPickerTests: XCTestCase {
    @MainActor
    func testMenuStructureAndSelection() throws {
        var selection = ColorBalanceMode.threeWay
        let binding = Binding(
            get: { selection },
            set: { selection = $0 }
        )
        let sections: [PixelmatorMenuSection<ColorBalanceMode>] = [
            PixelmatorMenuSection(title: "Color Wheels", options: [
                (value: .master, label: ColorBalanceMode.master.title),
                (value: .threeWay, label: ColorBalanceMode.threeWay.title),
            ]),
            PixelmatorMenuSection(title: "Sliders", options: [
                (value: .shadows, label: ColorBalanceMode.shadows.title),
                (value: .midtones, label: ColorBalanceMode.midtones.title),
                (value: .highlights, label: ColorBalanceMode.highlights.title),
            ]),
        ]
        let host = NSHostingView(rootView: PixelmatorGroupedPicker(
            selection: binding, sections: sections
        ).frame(width: 220, height: 28))
        host.frame = NSRect(x: 0, y: 0, width: 220, height: 28)
        host.layoutSubtreeIfNeeded()
        host.displayIfNeeded()

        let button = try XCTUnwrap(Self.findPopUp(in: host))
        let menu = try XCTUnwrap(button.menu)
        XCTAssertEqual(menu.items.map(\.title), [
            "Color Wheels", "Master", "3-Way Color", "",
            "Sliders", "Shadows", "Midtones", "Highlights",
        ])
        XCTAssertEqual(menu.items[2].state, .on)
        XCTAssertEqual(menu.items[5].state, .off)
        XCTAssertEqual(button.titleOfSelectedItem, "3-Way Color")

        let shadows = menu.items[5]
        _ = shadows.target?.perform(shadows.action, with: shadows)
        XCTAssertEqual(selection, .shadows)
    }

    private static func findPopUp(in view: NSView) -> NSPopUpButton? {
        if let popup = view as? NSPopUpButton { return popup }
        for sub in view.subviews {
            if let found = findPopUp(in: sub) { return found }
        }
        return nil
    }
}

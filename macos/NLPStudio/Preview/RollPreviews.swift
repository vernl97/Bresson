import SwiftUI

// MARK: - RollGridView

#Preview("Roll Grid — 12 Frames") {
    RollGridView(store: PreviewFixtures.rollStore())
        .previewCanvas(width: 1080, height: 760)
}

#Preview("Roll Grid — Exposure Variance Banner") {
    RollGridView(store: PreviewFixtures.rollStore { $0.roll?.exposure_note = 1.4 })
        .previewCanvas(width: 1080, height: 760)
}

#Preview("Roll Grid — Auto Convert Progress") {
    RollGridView(store: PreviewFixtures.rollStore { store in
        store.roll?.auto_busy = true
        store.roll?.auto_progress = WireProgress(total: 12, done: 5)
    })
    .previewCanvas(width: 1080, height: 760)
}

#Preview("Roll Grid — Export Progress") {
    RollGridView(store: PreviewFixtures.rollStore {
        $0.roll?.export_progress = WireProgress(total: 12, done: 4)
    })
    .previewCanvas(width: 1080, height: 760)
}

#Preview("Roll Grid — Quick Look") {
    RollGridView(store: PreviewFixtures.rollStore { $0.quickLookIndex = 2 })
        .previewCanvas(width: 1080, height: 760)
}

#Preview("Roll Grid — Empty Roll") {
    RollGridView(store: PreviewFixtures.rollStore(frameCount: 0))
        .previewCanvas(width: 1080, height: 760)
}

// MARK: - RollToolbarViews

#Preview("Roll Filter Pills — All") {
    RollFilterPills(store: PreviewFixtures.rollStore())
        .previewCanvas(width: 360, height: 64)
}

#Preview("Roll Filter Pills — Picks Active") {
    RollFilterPills(store: PreviewFixtures.rollStore { $0.roll?.filter = "picks" })
        .previewCanvas(width: 360, height: 64)
}

#Preview("Roll Size Slider Pill") {
    RollSizeSliderPill(store: PreviewFixtures.rollStore())
        .previewCanvas(width: 300, height: 64)
}

// MARK: - RollBottomBarView

#Preview("Roll Bottom Bar — Idle") {
    RollBottomBarView(store: PreviewFixtures.rollStore())
        .previewCanvas(width: 640, height: 120)
}

#Preview("Roll Bottom Bar — Auto Convert Progress") {
    RollBottomBarView(store: PreviewFixtures.rollStore { store in
        store.roll?.auto_busy = true
        store.roll?.auto_progress = WireProgress(total: 12, done: 5)
    })
    .previewCanvas(width: 640, height: 120)
}

// MARK: - RollFrameTileView

@MainActor private func rollTilePreview(
    index: Int, frame: WireFrameSummary? = nil,
    isSelected: Bool = false, isActive: Bool = false
) -> some View {
    RollFrameTileView(
        store: PreviewFixtures.rollStore(),
        index: index,
        frame: frame ?? PreviewFixtures.sampleFrame(index: index),
        isSelected: isSelected,
        isActive: isActive,
        rollFrameCount: 12,
        filter: "all"
    )
    .previewCanvas(width: 200, height: 230)
}

#Preview("Roll Frame Tile — Normal") {
    rollTilePreview(index: 0)
}

#Preview("Roll Frame Tile — Selected + Active") {
    rollTilePreview(
        index: 1, frame: PreviewFixtures.sampleFrame(index: 1, flag: .pick),
        isSelected: true, isActive: true)
}

#Preview("Roll Frame Tile — Pick Flagged") {
    rollTilePreview(index: 4, frame: PreviewFixtures.sampleFrame(index: 4, flag: .pick))
}

#Preview("Roll Frame Tile — Rejected") {
    rollTilePreview(index: 6, frame: PreviewFixtures.sampleFrame(index: 6, flag: .reject))
}

#Preview("Roll Frame Tile — Unconverted") {
    rollTilePreview(index: 5, frame: PreviewFixtures.sampleFrame(index: 5, converted: false))
}

// MARK: - RollQuickLookOverlay

#Preview("Roll Quick Look Overlay — Positive") {
    RollQuickLookOverlay(store: PreviewFixtures.rollStore { $0.quickLookIndex = 3 })
        .previewCanvas(width: 980, height: 680)
}

#Preview("Roll Quick Look Overlay — Negative") {
    RollQuickLookOverlay(store: PreviewFixtures.rollStore { store in
        store.quickLookIndex = 3
        store.showNegatives = true
    })
    .previewCanvas(width: 980, height: 680)
}

// MARK: - Floating Bar Buttons

#Preview("Roll Bar Icon Button") {
    HStack(spacing: 4) {
        RollBarIconButton(symbol: "chevron.left", help: "Previous Frame") {}
        RollBarIconButton(symbol: "flag.fill", tint: EditorColor.statusPick, help: "Pick") {}
        RollBarIconButton(symbol: "xmark", help: "Close") {}
    }
    .previewCanvas(width: 180, height: 64)
}

#Preview("Roll Bar Text Button") {
    RollBarTextButton(title: "Stop") {}
        .previewCanvas(width: 140, height: 64)
}

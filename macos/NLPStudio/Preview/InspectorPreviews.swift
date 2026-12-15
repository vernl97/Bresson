import SwiftUI

// MARK: - Inspector container

#Preview("Inspector — Adjust Converted") {
    let store = PreviewFixtures.editorStore()
    InspectorContainerView(store: store)
        .frame(width: 280, height: 760)
        .background(EditorColor.canvas)
        .preferredColorScheme(.dark)
}

#Preview("Inspector — Adjust Unconverted") {
    let store = PreviewFixtures.editorStore(converted: false)
    InspectorContainerView(store: store)
        .frame(width: 280, height: 760)
        .background(EditorColor.canvas)
        .preferredColorScheme(.dark)
}

@MainActor private func inspectorPreview(store: EditorStore) -> some View {
    InspectorContainerView(store: store)
        .frame(width: 280, height: 760)
        .background(EditorColor.canvas)
        .preferredColorScheme(.dark)
}

#Preview("Inspector — Crop Tool") {
    inspectorPreview(store: PreviewFixtures.editorStore { store in
        store.activeTool = .crop
        store.cropState.insets = [0.05, 0.04, 0.06, 0.05]
        store.cropState.angle = 1.5
    })
}

#Preview("Inspector — Heal Tool") {
    inspectorPreview(store: PreviewFixtures.editorStore { $0.activeTool = .heal })
}

#Preview("Inspector — Burn Tool") {
    inspectorPreview(store: PreviewFixtures.editorStore { $0.activeTool = .burn })
}

#Preview("Inspector — White Balance Tool") {
    inspectorPreview(store: PreviewFixtures.editorStore { $0.activeTool = .whiteBalance })
}

#Preview("Inspector — Print Curves") {
    inspectorPreview(store: PreviewFixtures.editorStore { $0.showPrintCurves = true })
}

// MARK: - Histogram card

#Preview("Histogram Card — Live") {
    HistogramCardView(store: PreviewFixtures.editorStore())
        .previewPanel()
}

#Preview("Histogram Card — Print Curves") {
    HistogramCardView(store: PreviewFixtures.editorStore { $0.showPrintCurves = true })
        .previewPanel()
}

#Preview("Histogram Card — Frozen") {
    HistogramCardView(store: PreviewFixtures.editorStore { $0.editor?.hist_frozen = true })
        .previewPanel()
}

// MARK: - Individual cards

#Preview("White Balance Card — Modified") {
    WhiteBalanceCardView(store: PreviewFixtures.editorStore())
        .previewPanel()
}

#Preview("Basic Tone Card — Modified") {
    BasicToneCardView(store: PreviewFixtures.editorStore())
        .previewPanel()
}

#Preview("Colour Look Card — Modified") {
    ColourLookCardView(store: PreviewFixtures.editorStore())
        .previewPanel()
}

#Preview("Colour Look Card — Sliders") {
    ColourLookCardView(store: PreviewFixtures.editorStore { $0.colorBalanceMode = .highlights })
        .previewPanel()
}

#Preview("Finishing Card — Default") {
    FinishingCardView(store: PreviewFixtures.editorStore())
        .previewPanel()
}

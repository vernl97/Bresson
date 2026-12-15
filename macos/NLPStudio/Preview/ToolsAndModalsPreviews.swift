import AppKit
import SwiftUI

// Previews for the editor tool cards, canvas overlays, and modal sheets.
// Every helper below is file-private so the preview file adds no app symbols.

private let previewImageRect = CGRect(x: 40, y: 40, width: 640, height: 400)

@MainActor private func previewCropCardStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.activeTool = .crop
    store.cropState.insets = [6, 8, 5, 7]
    store.cropState.angle = 2.5
    store.cropState.aspect = "Free"
    store.cropState.lockedAspect = "Free"
    store.cropState.gridMode = .always
    return store
}

@MainActor private func previewHealCardStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.activeTool = .heal
    store.healState.mode = "Heal"
    store.healState.selectedIndex = 0
    store.healState.radius = 0.02
    store.healState.opacity = 85
    return store
}

@MainActor private func previewBurnCardStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.activeTool = .burn
    store.burnState.mode = .burn
    store.burnState.showOverlay = true
    store.burnState.ev = 0.65
    store.burnState.radius = 0.06
    return store
}

@MainActor private func previewCropOverlayStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.activeTool = .crop
    store.cropState.insets = [8, 10, 6, 9]
    store.cropState.angle = 1.5
    store.cropState.aspect = "Free"
    store.cropState.gridMode = .always
    return store
}

@MainActor private func previewHealOverlayStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.activeTool = .heal
    store.healState.selectedIndex = 0
    store.healState.mode = "Heal"
    store.healState.overlayMode = .always
    return store
}

@MainActor private func previewBurnOverlayStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.activeTool = .burn
    store.burnState.mode = .dodge
    store.burnState.showOverlay = true
    store.burnState.ev = 0.5
    return store
}

@MainActor private func previewConvertRollStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    var dialog = WireConvertDialog()
    dialog.targets = [0, 1, 2]
    dialog.as_roll = true
    dialog.settings = PreviewFixtures.sampleSettings
    store.roll?.convert_dialog = dialog
    return store
}

@MainActor private func previewConvertSingleStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    var dialog = WireConvertDialog()
    dialog.targets = [2]
    dialog.as_roll = false
    dialog.settings = PreviewFixtures.sampleSettings
    store.roll?.convert_dialog = dialog
    return store
}

@MainActor private func previewExportStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.roll?.export_targets = [0, 1]
    return store
}

@MainActor private func previewFilmRollStore() -> EditorStore {
    let store = PreviewFixtures.editorStore()
    store.settings.use_roll = true
    return store
}

private struct CropPixelFieldPreview: View {
    @State private var value = 64

    var body: some View {
        CropPixelField(title: "Left", value: $value, range: 0...100)
    }
}

@MainActor
private struct ToolOverlayPreview<Overlay: View>: View {
    let overlay: Overlay
    @State private var image = PreviewFixtures.sampleImage()

    var body: some View {
        ZStack {
            Image(nsImage: image)
                .resizable()
                .frame(width: 720, height: 480)
            overlay
        }
        .frame(width: 720, height: 480)
        .preferredColorScheme(.dark)
    }
}

// MARK: - Tool cards

#Preview("Tool Card — Crop") {
    CropToolCardView(store: previewCropCardStore())
        .previewPanel()
}

#Preview("Tool Card — Spot Heal") {
    HealToolCardView(store: previewHealCardStore())
        .previewPanel()
}

#Preview("Tool Card — Dodge & Burn") {
    BurnToolCardView(store: previewBurnCardStore())
        .previewPanel()
}

#Preview("Tool Control — Crop Pixel Field") {
    CropPixelFieldPreview()
        .previewPanel(width: 280)
}

// MARK: - Canvas overlays

#Preview("Tool Overlay — Crop") {
    ToolOverlayPreview(overlay: CropOverlayView(
        store: previewCropOverlayStore(), imageRect: previewImageRect))
}

#Preview("Tool Overlay — Spot Heal") {
    ToolOverlayPreview(overlay: HealOverlayView(
        store: previewHealOverlayStore(), imageRect: previewImageRect))
}

#Preview("Tool Overlay — Dodge & Burn") {
    ToolOverlayPreview(overlay: BurnOverlayView(
        store: previewBurnOverlayStore(), imageRect: previewImageRect))
}

// MARK: - Modal sheets

#Preview("Sheet — Convert Roll") {
    ConvertSheetView(store: previewConvertRollStore())
        .previewSheet()
}

#Preview("Sheet — Convert Single Frame") {
    ConvertSheetView(store: previewConvertSingleStore())
        .previewSheet()
}

#Preview("Sheet — Export") {
    ExportSheetView(store: previewExportStore())
        .previewSheet()
}

#Preview("Sheet — Film & Roll") {
    FilmRollSheetView(store: previewFilmRollStore())
        .previewSheet()
}

#Preview("Sheet — Keyboard Shortcuts") {
    ShortcutsSheetView(store: PreviewFixtures.emptyStore())
        .previewSheet()
}

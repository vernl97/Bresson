import SwiftUI

/// Active tool's canvas overlay while Crop, Heal or Burn is selected.
struct CanvasToolOverlay: View {
    @Bindable var store: EditorStore
    let imageRect: CGRect

    @ViewBuilder
    var body: some View {
        switch store.activeTool {
        case .crop: CropOverlayView(store: store, imageRect: imageRect)
        case .heal: HealOverlayView(store: store, imageRect: imageRect)
        case .burn: BurnOverlayView(store: store, imageRect: imageRect)
        default: EmptyView()
        }
    }
}

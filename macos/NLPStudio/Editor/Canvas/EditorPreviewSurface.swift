import SwiftUI

/// Leaf so hot preview/Metal inputs only re-evaluate this surface instead of
/// the whole canvas while dragging sliders.
struct EditorPreviewSurface: View {
    @Bindable var store: EditorStore
    let imageRect: CGRect

    var body: some View {
        MetalPreviewView(
            neg: store.metalNeg,
            view: store.metalView,
            local: store.metalLocal,
            beforeView: store.showSplit ? store.metalBeforeView : nil,
            beforeLocal: store.showSplit ? store.metalBeforeLocal : nil,
            splitPosition: store.showSplit ? Float(store.splitPosition) : nil,
            overlay: store.metalOverlay,
            imageRect: imageRect,
            straightenDegrees: store.activeTool == .crop ? store.cropState.angle : 0
        )
    }
}

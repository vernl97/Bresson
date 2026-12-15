import SwiftUI

/// Right-click menu on the Adjust canvas (mirrors
/// src/app/editor/canvas/menu.rs).
struct CanvasContextMenu: View {
    @Bindable var store: EditorStore
    let canvasSize: CGSize
    let reduceMotion: Bool
    let onZoom: (_ factor: Double, _ point: CGPoint, _ canvasSize: CGSize) -> Void

    var body: some View {
        Button("Auto crop") { store.enterCrop(); store.detectCrop() }
        Button("Crop & straighten…") { store.enterCrop() }
        Divider()
        Button("Rotate left") { store.rotate(clockwise: false) }
        Button("Rotate right") { store.rotate(clockwise: true) }
        Button("Flip horizontally") { store.flipHorizontal() }
        Divider()
        Button("Pick white balance") { store.selectTool(.whiteBalance) }
        Button("Pick film base") { store.startPickFilmBase() }
        Divider()
        Button { store.toggleBefore() } label: {
            HStack(spacing: Spacing.s) {
                Text("Before / after"); Spacer()
                if store.showBefore { Image(systemName: "checkmark") }
            }
        }
        Button { store.toggleSplit() } label: {
            HStack(spacing: Spacing.s) {
                Text("Split view"); Spacer()
                if store.showSplit { Image(systemName: "checkmark") }
            }
        }
        Button("Show clipping") { store.toggleClipping() }
            .disabled(!store.isConverted)
        Button(store.zoom > 1.01 ? "Zoom to fit" : "Zoom in") {
            if store.zoom > 1.01 {
                store.setZoom(1, animated: !reduceMotion)
            } else {
                let center = CGPoint(x: canvasSize.width / 2, y: canvasSize.height / 2)
                withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) {
                    onZoom(2.0, center, canvasSize)
                }
            }
        }
        Divider()
        Button("Reset edits") { store.resetAllEdits() }
    }
}

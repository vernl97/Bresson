import AppKit
import SwiftUI

/// Toolbar Export button backed by an AppKit menu so the macOS share
/// services keep their real app icons (`NSMenuItem.image`); SwiftUI `Menu`
/// drops custom `NSImage` icons from its button labels.
struct ExportMenuButton: View {
    @Bindable var store: EditorStore
    let disabled: Bool
    @State private var anchorView: NSView?

    var body: some View {
        Button(action: presentMenu) {
            // Single-square glyph: the .on.square stack's ink renders
            // ~20pt tall at toolbar size vs ~17pt for its neighbours.
            Label("Export", systemImage: "square.and.arrow.up")
        }
        .disabled(disabled)
        .help("Share, Quick Export or Export… (⌘E)")
        .background { ExportMenuAnchor { anchorView = $0 } }
    }

    private func presentMenu() {
        let menu = ExportMenuBuilder(store: store, anchorView: anchorView).build()
        guard let anchorView, let window = anchorView.window else {
            menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
            return
        }
        let rectInWindow = anchorView.convert(anchorView.bounds, to: nil)
        let rectOnScreen = window.convertToScreen(rectInWindow)
        let point = NSPoint(x: rectOnScreen.minX, y: rectOnScreen.minY - 6)
        menu.popUp(positioning: nil, at: point, in: nil)
    }
}

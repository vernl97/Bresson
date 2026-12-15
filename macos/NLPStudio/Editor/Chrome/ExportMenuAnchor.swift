import AppKit
import SwiftUI

/// Invisible view marking where the Export button sits, to anchor the menu.
struct ExportMenuAnchor: NSViewRepresentable {
    let onResolve: (NSView) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = AnchorView()
        Task { @MainActor in onResolve(view) }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}

    private final class AnchorView: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

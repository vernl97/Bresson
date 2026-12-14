import AppKit
import SwiftUI

/// Blurs the desktop behind the focused welcome window, so its dark panels
/// keep the very slight translucency of the Pixelmator start window.
struct WelcomeWindowBackground: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .hudWindow
        view.blendingMode = .behindWindow
        view.state = .followsWindowActiveState
        view.isEmphasized = false
        return view
    }

    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {}
}

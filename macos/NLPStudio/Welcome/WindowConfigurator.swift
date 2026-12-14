import AppKit
import SwiftUI

/// Applies the welcome window's small floating-card chrome to the hosting
/// `NSWindow`, and restores the full editor window once a document opens.
struct WindowConfigurator: NSViewRepresentable {
    var isWelcome: Bool

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeNSView(context: Context) -> NSView {
        let view = WindowCaptureView()
        view.onWindowChange = { window in
            context.coordinator.configure(window: window, isWelcome: isWelcome)
        }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        context.coordinator.configure(window: nsView.window, isWelcome: isWelcome)
    }

    @MainActor
    final class Coordinator {
        private weak var configuredWindow: NSWindow?
        private var configuredWelcome: Bool?

        func configure(window: NSWindow?, isWelcome: Bool) {
            guard let window else { return }
            guard configuredWindow !== window || configuredWelcome != isWelcome else { return }
            configuredWindow = window
            configuredWelcome = isWelcome

            // Window geometry changes re-enter SwiftUI's layout pass; apply
            // them on the next main-loop turn instead of mid-update.
            DispatchQueue.main.async { [weak self, weak window] in
                MainActor.assumeIsolated {
                    guard let self, let window else { return }
                    self.apply(window: window, isWelcome: isWelcome)
                }
            }
        }

        private func apply(window: NSWindow, isWelcome: Bool) {
            window.titleVisibility = isWelcome ? .hidden : .visible
            // SwiftUI's unified toolbar uses a transparent titlebar; keep that
            // in the editor/roll states instead of switching it off, which is
            // what the working commit relied on for titlebar dragging.
            window.titlebarAppearsTransparent = true
            for button in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                window.standardWindowButton(button)?.isHidden = isWelcome
            }
            // Both the welcome card and the editor/roll window are dragged by
            // their background/titlebar band; never turn this off for the
            // non-welcome state (that broke window dragging in 8f5c197).
            window.isMovableByWindowBackground = true
            window.isOpaque = !isWelcome
            window.backgroundColor = isWelcome ? .clear : .windowBackgroundColor
            window.alphaValue = 1.0

            if isWelcome {
                window.setContentSize(NSSize(width: 780, height: 440))
                window.center()
            } else if let screen = window.screen ?? NSScreen.main {
                // Opening a photo or roll takes over the whole usable screen.
                window.setFrame(screen.visibleFrame, display: true)
            }
        }
    }
}

private final class WindowCaptureView: NSView {
    var onWindowChange: ((NSWindow?) -> Void)?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        onWindowChange?(window)
    }
}

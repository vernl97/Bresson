import AppKit
import SwiftUI

/// Tracks the Space key while a canvas overlay is on screen. Space is a
/// plain key, not a modifier flag, so keyDown/keyUp are watched through a
/// local `NSEvent` monitor; the monitor is removed on disappear and the
/// bound state cleared.
private struct SpaceKeyMonitorModifier: ViewModifier {
    @Binding var isHeld: Bool
    @State private var monitor: Any?

    func body(content: Content) -> some View {
        content
            .onAppear {
                monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { event in
                    if event.keyCode == 49 {
                        let held = event.type == .keyDown
                        if isHeld != held { isHeld = held }
                    }
                    return event
                }
            }
            .onDisappear {
                if let monitor { NSEvent.removeMonitor(monitor) }
                monitor = nil
                if isHeld { isHeld = false }
            }
    }
}

extension View {
    /// Mirrors Space keyDown/keyUp into `isHeld` for the lifetime of the view.
    func spaceKeyMonitor(isHeld: Binding<Bool>) -> some View {
        modifier(SpaceKeyMonitorModifier(isHeld: isHeld))
    }
}

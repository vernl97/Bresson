import AppKit
import SwiftUI

@MainActor
enum EditorMotion {
    static var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    static func resolved(_ animation: Animation) -> Animation? { reduceMotion ? nil : animation }
    static func withAnimation(_ animation: Animation, _ body: () -> Void) {
        SwiftUI.withAnimation(resolved(animation), body)
    }
}

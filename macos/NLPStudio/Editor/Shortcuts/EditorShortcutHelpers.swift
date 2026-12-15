import AppKit
import Foundation

extension EditorStore {
    var anyModalOpen: Bool {
        showFilmSheet || showShortcutsSheet
            || convertDialogOpen || exportDialogOpen
            || exposurePrompt != nil
    }

    /// Roll view is showing (a roll is open, no frame is being edited).
    var isRollView: Bool {
        hasOpenRoll && !hasOpenFrame
    }
}

/// Sends a standard text-editing action to the first responder when a
/// text field/view is being edited; returns whether it was forwarded.
@MainActor
func forwardToTextResponder(_ selectorName: String) -> Bool {
    guard EditorKeyHandler.isEditingText(),
          let responder = NSApp.keyWindow?.firstResponder
    else { return false }
    let selector = Selector(selectorName)
    guard responder.responds(to: selector) else { return false }
    return NSApp.sendAction(selector, to: nil, from: nil)
}

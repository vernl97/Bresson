import AppKit
import SwiftUI

/// Lightweight single-key editor shortcuts via a local event monitor,
/// matching the menu commands in `EditorCommands` and the reference table
/// in `ShortcutsSheetView`. Guarded so plain keys NEVER fire while a text
/// field is first responder or while any sheet/modal is open; handled keys
/// are consumed (returning nil) so the matching menu items do not also fire.
@MainActor
final class EditorKeyHandler {
    private weak var store: EditorStore?
    private var monitor: Any?

    init(store: EditorStore) {
        self.store = store
    }

    func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) {
            [weak self, weak store] event in
            // Local monitors fire synchronously on the main thread; the box
            // only lets the event cross into `assumeIsolated` under Swift 6.
            let box = EventBox(event)
            let result: EventBox? = MainActor.assumeIsolated {
                guard let self, let store else { return box }
                guard let handled = self.handle(box.event, store: store) else { return nil }
                return EventBox(handled)
            }
            return result?.event
        }
    }

    func uninstall() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
            self.monitor = nil
        }
    }

    static func isEditingText() -> Bool {
        guard let responder = NSApp.keyWindow?.firstResponder else { return false }
        return responder is NSTextView || responder is NSTextField
    }

    private func isModalOpen(store: EditorStore) -> Bool {
        NSApp.keyWindow?.isSheet == true
            || store.showFilmSheet || store.showShortcutsSheet
            || store.convertDialogOpen || store.exportDialogOpen
            || store.exposurePrompt != nil
    }

    private func handle(_ event: NSEvent, store: EditorStore) -> NSEvent? {
        guard !Self.isEditingText(), !isModalOpen(store: store) else { return event }

        let flags = event.modifierFlags
        // ⌘+/⌘− zoom here, routed by context (editor canvas vs roll
        // thumbnails): keycodes 24/27 cover = and ⇧=, which the Zoom
        // menu's "+" equivalent can miss. Consumed so menus don't re-fire.
        if flags.contains(.command), !flags.contains(.control), !flags.contains(.option),
           event.keyCode == 24 || event.keyCode == 27 {
            let increase = event.keyCode == 24
            if store.hasOpenFrame {
                store.setZoom(increase ? store.zoom * 1.5 : store.zoom / 1.5)
            } else if store.hasOpenRoll {
                store.stepRollZoom(zoomIn: increase)
            } else {
                return event
            }
            return nil
        }
        // Plain keys only: ⌘⌃⌥ combinations belong to the menus.
        guard !flags.contains(.command), !flags.contains(.control),
              !flags.contains(.option)
        else { return event }
        let shift = flags.contains(.shift)

        if !store.hasOpenFrame {
            return handleRollKey(event, shift: shift, store: store)
        }

        // With the filmstrip open, ↑/↓ step frames through it (see
        // `frameStepDelta`); ←/→ never step, and ↑/↓ pass through while
        // cropping so the crop card keeps its arrows and a pending crop
        // isn't discarded by navigating away.
        if let delta = Self.frameStepDelta(
            keyCode: event.keyCode, filmstripVisible: store.isFilmstripVisible,
            isCropping: store.activeTool == .crop) {
            store.stepFrame(delta); return nil
        }
        if event.keyCode == 125 || event.keyCode == 126 { return event }

        // Editing keys first (Esc, Return, Delete), as in the editor.
        switch event.keyCode {
        case 53: // Esc
            if store.activeTool != .adjust {
                store.cancelActiveTool()
            } else if store.hasOpenRoll && !(store.roll?.single_mode ?? false) {
                store.leaveEditor()
            }
            return nil
        case 36, 76: // Return / keypad Enter
            if store.activeTool == .crop {
                store.applyCrop(); return nil
            }
            if store.activeTool == .heal || store.activeTool == .burn {
                store.cancelActiveTool(); return nil
            }
            return event
        case 51, 117: // Delete
            guard store.activeTool == .heal else { return event }
            store.healDeleteSelected(); return nil
        default: break
        }

        if event.characters == "?" {
            store.showShortcutsSheet = true
            return nil
        }
        switch event.keyCode {
        case 33: stepBrush(store: store, larger: false); return nil // [
        case 30: stepBrush(store: store, larger: true); return nil // ]
        case 24: store.setZoom(store.zoom * 1.5); return nil // + / =
        case 27: store.setZoom(store.zoom / 1.5); return nil // −
        default: break
        }

        switch (event.charactersIgnoringModifiers ?? "").lowercased() {
        case "w":
            store.selectTool(store.activeTool == .whiteBalance ? .adjust : .whiteBalance)
        case "c":
            if store.activeTool == .crop { store.applyCrop() } else { store.selectTool(.crop) }
        case "q":
            store.selectTool(store.activeTool == .heal ? .adjust : .heal)
        case "k":
            store.selectTool(store.activeTool == .burn ? .adjust : .burn)
        case "o": // dodge & burn overlay, while brushing
            guard store.activeTool == .burn else { return event }
            store.burnState.showOverlay.toggle()
            store.refreshPreview()
        case "p": store.toggleFlag("Pick")
        case "x": store.toggleFlag("Reject")
        case "u": store.toggleFlag("None")
        case "b":
            if shift { store.toggleSplit() } else { store.toggleBefore() }
        case "j": store.toggleClipping()
        case "f":
            EditorMotion.withAnimation(EditorAnimation.panelSpring) {
                store.showFilmstrip.toggle()
            }
        case "i": store.showInfo.toggle()
        case "h": store.flipHorizontal()
        default: return event
        }
        return nil
    }

    private func handleRollKey(_ event: NSEvent, shift: Bool, store: EditorStore) -> NSEvent? {
        guard store.hasOpenRoll else {
            if event.characters == "?" {
                store.showShortcutsSheet = true
                return nil
            }
            return event
        }
        switch event.keyCode {
        case 123: store.moveGridSelection(dx: -1, dy: 0, extend: shift); return nil // ←
        case 124: store.moveGridSelection(dx: 1, dy: 0, extend: shift); return nil // →
        case 126: store.moveGridSelection(dx: 0, dy: -1, extend: shift); return nil // ↑
        case 125: store.moveGridSelection(dx: 0, dy: 1, extend: shift); return nil // ↓
        case 36, 76: store.openLeadSelectedInEditor(); return nil // Return
        case 49: store.toggleQuickLook(); return nil // Space
        case 53: // Esc
            if store.quickLookIndex != nil {
                store.quickLookIndex = nil
            } else {
                store.clearSelection()
            }
            return nil
        case 24: store.stepRollZoom(zoomIn: true); return nil // + / =
        case 27: store.stepRollZoom(zoomIn: false); return nil // −
        default: break
        }
        if event.characters == "?" {
            store.showShortcutsSheet = true
            return nil
        }
        switch (event.charactersIgnoringModifiers ?? "").lowercased() {
        case "p": store.toggleSelectionFlag(.pick); return nil
        case "x": store.toggleSelectionFlag(.reject); return nil
        case "u": store.flagSelection(.none); return nil
        case "n": store.toggleShowNegatives(); return nil
        default: return event
        }
    }

    /// Frame delta for an arrow key in the editor, or nil to let the event
    /// pass through. ↑/↓ step previous/next only while the filmstrip is
    /// open, following its vertical order; ←/→ never step — they adjust
    /// focused sliders/steppers and scroll views. While cropping every
    /// arrow passes through (see the call site).
    static func frameStepDelta(
        keyCode: UInt16, filmstripVisible: Bool, isCropping: Bool) -> Int?
    {
        guard filmstripVisible, !isCropping else { return nil }
        switch keyCode {
        case 126: return -1 // ↑
        case 125: return 1 // ↓
        default: return nil
        }
    }

    private func stepBrush(store: EditorStore, larger: Bool) {
        if store.activeTool == .heal {
            store.healStepSize(larger: larger)
        } else if store.activeTool == .burn {
            store.burnStepSize(larger: larger)
        }
    }
}

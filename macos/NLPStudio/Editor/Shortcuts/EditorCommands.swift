import AppKit
import SwiftUI

/// Native macOS menu-bar commands for the editor, mirroring
/// `src/app/editor/shortcuts.rs` and the Everywhere group of
/// `src/app/shortcuts.rs`. Undo/redo and copy/paste are forwarded to the
/// first responder while a text field is being edited, so sheet text
/// fields keep their standard behaviour; otherwise they act on the frame.
///
/// Each command group is its own leaf `Commands` value so snapshot ticks
/// only invalidate the groups whose enablement flags actually changed.
struct EditorCommands: Commands {
    @Bindable var store: EditorStore

    var body: some Commands {
        EditorFileCommands(store: store)
        EditorUndoRedoCommands(store: store)
        EditorPasteboardCommands(store: store)
        EditorToolbarCommands(store: store)
    }
}

private extension EditorStore {
    var anyModalOpen: Bool {
        showFilmSheet || showShortcutsSheet
            || convertDialogOpen || exportDialogOpen
            || exposurePrompt != nil
    }
}

private struct EditorFileCommands: Commands {
    @Bindable var store: EditorStore

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("Open…") { store.openPanel() }
                .keyboardShortcut("o", modifiers: .command)
            Button("Export…") { store.openExportDialog() }
                .keyboardShortcut("e", modifiers: .command)
                .disabled(!store.hasOpenFrame && !store.hasRollFrames)
        }
    }
}

private struct EditorUndoRedoCommands: Commands {
    @Bindable var store: EditorStore

    var body: some Commands {
        CommandGroup(replacing: .undoRedo) {
            Button("Undo") {
                if !forwardToTextResponder("undo:") { store.undo() }
            }
            .keyboardShortcut("z", modifiers: .command)
            Button("Redo") {
                if !forwardToTextResponder("redo:") { store.redo() }
            }
            .keyboardShortcut("z", modifiers: [.command, .shift])
        }
    }
}

private struct EditorPasteboardCommands: Commands {
    @Bindable var store: EditorStore

    var body: some Commands {
        CommandGroup(replacing: .pasteboard) {
            Button("Select All") {
                if !forwardToTextResponder("selectAll:") { store.selectAllShown() }
            }
            .keyboardShortcut("a", modifiers: .command)
            .disabled(store.hasOpenFrame || !store.hasOpenRoll || store.anyModalOpen)
            Divider()
            Button("Copy Settings") {
                if !forwardToTextResponder("copy:") { store.copySettings() }
            }
            .keyboardShortcut("c", modifiers: .command)
            Button("Paste Settings") {
                if !forwardToTextResponder("paste:") { store.pasteSettings() }
            }
            .keyboardShortcut("v", modifiers: .command)
            Button("Paste to Every Frame") { store.pasteSettingsToAll() }
                .keyboardShortcut("v", modifiers: [.command, .shift])
        }
    }
}

private struct EditorToolbarCommands: Commands {
    @Bindable var store: EditorStore

    var body: some Commands {
        let selectedInRoll = !(store.roll?.selected.isEmpty ?? true)
        CommandGroup(after: .toolbar) {
            Button("Rotate Left") {
                if store.hasOpenFrame { store.rotate(clockwise: false) }
                else { store.rotateSelection(clockwise: false) }
            }
            .keyboardShortcut("[", modifiers: .command)
            .disabled((!store.hasOpenFrame && !selectedInRoll) || store.anyModalOpen)
            Button("Rotate Right") {
                if store.hasOpenFrame { store.rotate(clockwise: true) }
                else { store.rotateSelection(clockwise: true) }
            }
            .keyboardShortcut("]", modifiers: .command)
            .disabled((!store.hasOpenFrame && !selectedInRoll) || store.anyModalOpen)
            Button("Flip Horizontally") { store.flipHorizontal() }
                .keyboardShortcut("h", modifiers: [])
                .disabled(!store.hasOpenFrame || store.anyModalOpen)
            Divider()
            Button("Before / After") { store.toggleBefore() }
                .keyboardShortcut("b", modifiers: [])
                .disabled(store.anyModalOpen)
            Button("Split View") { store.toggleSplit() }
                .keyboardShortcut("b", modifiers: .shift)
                .disabled(store.anyModalOpen)
            Button("Show Clipping") { store.toggleClipping() }
                .keyboardShortcut("j", modifiers: [])
                .disabled(store.anyModalOpen)
            Button("Filmstrip") { toggleFilmstrip(store) }
            .keyboardShortcut("f", modifiers: [])
            .disabled(store.anyModalOpen)
            Button("Image Info") { store.showInfo.toggle() }
                .keyboardShortcut("i", modifiers: [])
                .disabled(store.anyModalOpen)
            Toggle("Show Negatives", isOn: $store.negativesMenuShown)
            .keyboardShortcut("n", modifiers: [])
            .disabled(store.anyModalOpen || !store.hasOpenRoll || store.hasOpenFrame)
            Divider()
            Button("Zoom In") { store.setZoom(store.zoom * 1.5) }
                .keyboardShortcut("+", modifiers: .command)
                .disabled(store.anyModalOpen)
            Button("Zoom Out") { store.setZoom(store.zoom / 1.5) }
                .keyboardShortcut("-", modifiers: .command)
                .disabled(store.anyModalOpen)
            Button("Zoom to Fit") { store.setZoom(1.0) }
                .keyboardShortcut("0", modifiers: .command)
                .disabled(store.anyModalOpen)
            Divider()
            Button("Keyboard Shortcuts…") { store.showShortcutsSheet = true }
                .keyboardShortcut("?", modifiers: [])
                .disabled(store.anyModalOpen)
        }
    }
}

/// Toggles the filmstrip with the panel spring unless Reduce Motion is on.
@MainActor
private func toggleFilmstrip(_ store: EditorStore) {
    let animation: Animation? = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        ? nil : EditorAnimation.panelSpring
    withAnimation(animation) { store.showFilmstrip.toggle() }
}

/// Sends a standard text-editing action to the first responder when a
/// text field/view is being edited; returns whether it was forwarded.
@MainActor
private func forwardToTextResponder(_ selectorName: String) -> Bool {
    guard EditorKeyHandler.isEditingText(),
          let responder = NSApp.keyWindow?.firstResponder
    else { return false }
    let selector = Selector(selectorName)
    guard responder.responds(to: selector) else { return false }
    return NSApp.sendAction(selector, to: nil, from: nil)
}

/// Lightweight single-key editor shortcuts via a local event monitor,
/// mirroring `src/app/editor/shortcuts.rs` (`editor_shortcuts`). Guarded so
/// plain keys NEVER fire while a text field is first responder or while
/// any sheet/modal is open; handled keys are consumed (returning nil) so
/// the matching menu items above do not also fire.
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

        // Plain keys only: ⌘⌃⌥ combinations belong to the menus.
        let flags = event.modifierFlags
        guard !flags.contains(.command), !flags.contains(.control),
              !flags.contains(.option)
        else { return event }
        let shift = flags.contains(.shift)

        if !store.hasOpenFrame {
            return handleRollKey(event, shift: shift, store: store)
        }

        // Editing keys first (arrows, Esc, Return, Delete), as in egui.
        switch event.keyCode {
        case 123: // ←
            guard store.activeTool != .crop else { return event }
            store.stepFrame(-1); return nil
        case 124: // →
            guard store.activeTool != .crop else { return event }
            store.stepFrame(1); return nil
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
            toggleFilmstrip(store)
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
        case 24: store.setThumbSize(store.thumbSize + 24); return nil // + / =
        case 27: store.setThumbSize(store.thumbSize - 24); return nil // −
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

    private func stepBrush(store: EditorStore, larger: Bool) {
        if store.activeTool == .heal {
            store.healStepSize(larger: larger)
        } else if store.activeTool == .burn {
            store.burnStepSize(larger: larger)
        }
    }

    private final class EventBox: @unchecked Sendable {
        let event: NSEvent
        init(_ event: NSEvent) { self.event = event }
    }
}

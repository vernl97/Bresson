import SwiftUI

struct EditorPasteboardCommands: Commands {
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
            Divider()
            Button("Detect Frame") {
                store.detectFrames(store.rollConvertTargets)
            }
            .disabled(!store.isRollView || !store.hasRollConvertTargets || store.anyModalOpen)
        }
    }
}

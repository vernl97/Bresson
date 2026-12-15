import SwiftUI

struct EditorUndoRedoCommands: Commands {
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

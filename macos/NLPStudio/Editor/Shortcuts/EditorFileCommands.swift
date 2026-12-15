import SwiftUI

struct EditorFileCommands: Commands {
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

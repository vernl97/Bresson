import SwiftUI

struct EditorToolbarCommands: Commands {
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
            Button("Filmstrip") {
                EditorMotion.withAnimation(EditorAnimation.panelSpring) {
                    store.showFilmstrip.toggle()
                }
            }
            .keyboardShortcut("f", modifiers: [])
            .disabled(store.anyModalOpen)
            Button("Image Info") { store.showInfo.toggle() }
                .keyboardShortcut("i", modifiers: [])
                .disabled(store.anyModalOpen)
            Button("Film & Roll…") { store.showFilmSheet = true }
                .disabled(store.isWelcome || store.anyModalOpen)
            Toggle("Show Negatives", isOn: $store.negativesMenuShown)
            .keyboardShortcut("n", modifiers: [])
            .disabled(store.anyModalOpen || !store.hasOpenRoll || store.hasOpenFrame)
            Divider()
            Button("Zoom In") {
                if store.hasOpenFrame { store.setZoom(store.zoom * 1.5) }
                else { store.setThumbSize(store.thumbSize + 24) }
            }
            .keyboardShortcut("+", modifiers: .command)
            .disabled(store.anyModalOpen)
            Button("Zoom Out") {
                if store.hasOpenFrame { store.setZoom(store.zoom / 1.5) }
                else { store.setThumbSize(store.thumbSize - 24) }
            }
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

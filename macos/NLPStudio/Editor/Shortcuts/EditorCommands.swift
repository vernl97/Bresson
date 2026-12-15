import SwiftUI

/// Native macOS menu-bar commands for the editor, matching the shortcut
/// tables shown in `ShortcutsSheetView` and handled by `EditorKeyHandler`.
/// Undo/redo and copy/paste are forwarded to the first responder while a
/// text field is being edited, so sheet text fields keep their standard
/// behaviour; otherwise they act on the frame.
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

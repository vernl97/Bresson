import SwiftUI

/// Native two-column keyboard-shortcuts reference sheet (`?`), matching
/// the menu commands in `EditorCommands` and keys in `EditorKeyHandler`.
/// Shown while `store.showShortcutsSheet` is true.
struct ShortcutsSheetView: View {
    @Bindable var store: EditorStore

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            HStack(spacing: Spacing.m) {
                Text("Keyboard shortcuts")
                    .appText(.panelTitle)
                    .foregroundStyle(EditorColor.foregroundPrimary)
                Spacer(minLength: 0)
                Button("Close", systemImage: "xmark") {
                    store.showShortcutsSheet = false
                }
                .labelStyle(.iconOnly)
                .buttonStyle(PixelmatorIconButtonStyle())
                .help("Close (Esc)")
                .keyboardShortcut(.cancelAction)
            }
            ScrollView(.vertical, showsIndicators: true) {
                HStack(alignment: .top, spacing: Spacing.xl) {
                    groupView(title: "Editor", rows: Self.editorRows)
                        .frame(width: 350, alignment: .leading)
                    groupView(title: "Everywhere", rows: Self.everywhereRows)
                        .frame(width: 250, alignment: .leading)
                }
            }
            .frame(maxHeight: 520)
        }
        .padding(Spacing.xl)
        .frame(width: 680)
        .onExitCommand { store.showShortcutsSheet = false }
        .accessibilityIdentifier("shortcuts-sheet")
    }

    private func groupView(
        title: String, rows: [(keys: [String], description: String)]
    ) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            Text(title)
                .appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .padding(.bottom, Spacing.xxs)
            ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                HStack(alignment: .center, spacing: Spacing.m) {
                    HStack(spacing: Spacing.xxs) {
                        ForEach(row.keys, id: \.self) { key in
                            KeycapBadge(text: key)
                        }
                    }
                    .frame(width: 150, alignment: .leading)
                    Text(row.description)
                        .appText(.controlLabel)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.vertical, Spacing.xxs)
            }
        }
    }

    // MARK: - Shortcut tables

    private static let editorRows: [(keys: [String], description: String)] = [
        (["↑", "↓"], "Previous / next frame (filmstrip open)"),
        (["Esc"], "Back to the roll"),
        (["B"], "Before / after"),
        (["⇧", "B"], "Split view"),
        (["J"], "Show clipping"),
        (["W"], "Pick a neutral grey"),
        (["C"], "Crop & straighten"),
        (["Q"], "Spot healing"),
        (["K"], "Dodge & burn"),
        (["[", "]"], "Spot or brush size"),
        (["O"], "Dodge & burn overlay, while brushing"),
        (["Alt-drag"], "Burn while dodging, and back"),
        (["Space-drag"], "Pan the canvas (Heal/Burn; Adjust drags to pan)"),
        (["H"], "Flip horizontally"),
        (["F"], "Show / hide the filmstrip"),
        (["I"], "Show / hide the image info"),
        (["⌘", "E"], "Export this frame"),
        (["P", "X", "U"], "Pick / reject / unflag"),
        (["+", "−"], "Zoom in / out"),
        (["Double-click"], "Reset a slider (or click its label)"),
        (["Shift-drag"], "Move a slider finely"),
    ]

    private static let everywhereRows: [(keys: [String], description: String)] = [
        (["⌘", "Z"], "Undo"),
        (["⌘", "⇧", "Z"], "Redo"),
        (["⌘", "+ / −"], "Zoom in / out (canvas or roll thumbnails)"),
        (["⌘", "C"], "Copy settings"),
        (["⌘", "V"], "Paste settings"),
        (["⌘", "⇧", "V"], "Paste to every frame (editor)"),
        (["?"], "This sheet"),
    ]
}

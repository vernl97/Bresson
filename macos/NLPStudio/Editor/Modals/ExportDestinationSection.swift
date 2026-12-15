import SwiftUI

/// Save As / Where rows for `ExportSheetView`.
struct ExportDestinationSection: View {
    @Bindable var model: ExportDraft

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            ExportFormRow("Save As:") {
                TextField("{name}{suffix}", text: $model.draft.name_template)
                    .textFieldStyle(.roundedBorder)
                    .tint(EditorColor.accent)
                    .accessibilityLabel("File name template")
            }

            ExportFormRow("Where:") {
                HStack(spacing: Spacing.s) {
                    PixelmatorPicker(
                        selection: $model.destinationSelection,
                        options: Self.destinations,
                        accessibilityLabel: "Destination folder"
                    )
                    if model.draft.output_dir == nil && model.draft.placement == "Subfolder" {
                        TextField("Positives", text: $model.draft.subfolder)
                            .textFieldStyle(.roundedBorder)
                            .frame(width: 112)
                            .help("Subfolder name")
                            .accessibilityLabel("Subfolder name")
                    } else if model.draft.output_dir != nil {
                        Button("Choose…") { model.pickCustomFolder() }
                            .buttonStyle(.bordered)
                    }
                }
            }
        }
    }

    private static let destinations: [(value: String, label: String)] = [
        ("Subfolder", "Subfolder"), ("SameFolder", "Same Folder (Stack)"), ("Custom", "Custom Folder…")
    ]
}

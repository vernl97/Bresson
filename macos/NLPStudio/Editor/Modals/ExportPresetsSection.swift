import SwiftUI

/// Presets & File Name Tokens disclosure for `ExportSheetView`.
struct ExportPresetsSection: View {
    @Bindable var model: ExportDraft
    let store: EditorStore

    var body: some View {
        DisclosureGroup(isExpanded: $model.showPresetsAndTokens) {
            VStack(alignment: .leading, spacing: Spacing.s) {
                HStack(spacing: Spacing.s) {
                    PixelmatorPicker(
                        selection: $model.presetSelection,
                        options: model.presetOptions
                    )
                    if !model.isNamingPreset {
                        if model.isCurrentCustom {
                            Button("Delete") { model.deleteCurrentPreset(store: store) }.buttonStyle(.bordered)
                        } else {
                            Button("Save As…") {
                                model.presetDraftName = ""
                                model.isNamingPreset = true
                            }.buttonStyle(.bordered)
                        }
                    }
                }

                if model.isNamingPreset {
                    HStack(spacing: Spacing.s) {
                        TextField("Preset name", text: $model.presetDraftName)
                            .textFieldStyle(.roundedBorder)
                        Button("Save") { model.savePresetDraft(store: store) }
                            .buttonStyle(.borderedProminent)
                            .tint(EditorColor.accent)
                            .disabled(model.presetDraftName.trimmingCharacters(in: .whitespaces).isEmpty)
                        Button("Cancel") {
                            model.presetDraftName = ""
                            model.isNamingPreset = false
                        }.buttonStyle(.bordered)
                    }
                }

                LazyVGrid(columns: [GridItem(.adaptive(minimum: 68), alignment: .leading)], alignment: .leading, spacing: Spacing.xs) {
                    ForEach(Array(Self.tokens.enumerated()), id: \.offset) { _, token in
                        Button(token.token) { model.draft.name_template += token.token }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .help(token.tip)
                    }
                }
            }
            .padding(.top, Spacing.s)
        } label: {
            Text("Presets & File Name Tokens")
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundSecondary)
        }
    }

    private static let tokens: [(token: String, tip: String)] = [
        ("{name}", "Source file name"), ("{suffix}", "Suffix, e.g. -positive"),
        ("{n:03}", "Sequence number"), ("{stock}", "Film stock"),
        ("{iso}", "Film ISO"), ("{date}", "Scan date")
    ]
}

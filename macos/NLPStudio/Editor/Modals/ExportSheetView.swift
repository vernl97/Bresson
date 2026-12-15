import Foundation
import SwiftUI

/// Native macOS 26 export sheet matching Pixelmator Pro's clean two-column
/// form layout (right-aligned labels, full-width controls, coral-pink quality
/// slider with rounded % pill, muted summary line, and Cancel / coral-pink
/// Export footer) while keeping all Bresson export features.
struct ExportSheetView: View {
    @Bindable var store: EditorStore
    @State private var model: ExportDraft

    init(store: EditorStore) {
        self.store = store
        _model = State(initialValue: ExportDraft(store: store))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ExportDestinationSection(model: model)
                .padding(.horizontal, Spacing.xl)
                .padding(.top, Spacing.xl)
                .padding(.bottom, Spacing.l)

            Divider().overlay(EditorColor.cardHairline)

            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    ExportFormatSection(model: model)
                    summaryLine(fileName: model.previewFileName, outputDir: model.previewOutputDir)
                    ExportPresetsSection(model: model, store: store)
                }
                .padding(.horizontal, Spacing.xl)
                .padding(.vertical, Spacing.l)
            }
            .frame(maxHeight: 560)

            Divider().overlay(EditorColor.cardHairline)

            footer
                .padding(.horizontal, Spacing.xl)
                .padding(.vertical, Spacing.m)
        }
        .frame(width: 440)
        .task(id: model.draft) {
            let current = model.draft
            try? await Task.sleep(for: .milliseconds(80))
            guard !Task.isCancelled else { return }
            let preview = store.exportPreviewName(for: current)
            guard !Task.isCancelled else { return }
            model.previewFileName = preview?.fileName ?? ""
            model.previewOutputDir = preview?.outputDir ?? ""
        }
        .task(id: model.defaultsSnapshot) {
            let snapshot = model.defaultsSnapshot
            guard snapshot != model.lastCommitted else { return }
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            model.commitDefaults(snapshot, store: store)
        }
        .onChange(of: store.presets.builtin_export_presets) { _, presets in
            model.updateBuiltinPresets(presets)
        }
        .onDisappear { model.flushDefaults(store: store) }
        .accessibilityIdentifier("export-sheet")
    }

    private var dimensionsText: String? {
        guard let full = store.fullSize, full.count >= 2, full[0] > 0, full[1] > 0 else { return nil }
        let (fw, fh) = (Double(full[0]), Double(full[1]))
        if model.draft.long_edge == 0 || max(fw, fh) <= Double(model.draft.long_edge) {
            return "\(Int(fw)) × \(Int(fh)) px"
        }
        let scale = Double(model.draft.long_edge) / max(fw, fh)
        return "\(Int((fw * scale).rounded())) × \(Int((fh * scale).rounded())) px"
    }

    private func summaryLine(fileName: String, outputDir: String) -> some View {
        let folder = outputDir.isEmpty ? "" : URL(fileURLWithPath: outputDir).lastPathComponent
        let parts = [
            fileName.isEmpty ? nil : (model.targets.count > 1 ? "\(fileName) (+\(model.targets.count - 1))" : fileName),
            folder.isEmpty ? nil : folder,
            dimensionsText,
        ].compactMap { $0 }

        return Text(parts.joined(separator: "  ·  "))
            .appText(.caption)
            .foregroundStyle(EditorColor.foregroundTertiary)
            .lineLimit(1)
            .truncationMode(.middle)
            .frame(maxWidth: .infinity, alignment: .center)
            .padding(.top, Spacing.xs)
            .help(outputDir)
    }

    // MARK: - Footer (Cancel + coral-pink Export)

    private var footer: some View {
        HStack(spacing: Spacing.s) {
            Spacer(minLength: 0)
            Button("Cancel") {
                model.flushDefaults(store: store)
                store.dismissExportDialog()
            }
            .buttonStyle(.bordered)
            .controlSize(.large)
            .keyboardShortcut(.cancelAction)
            Button(model.targets.count > 1 ? "Export \(model.targets.count)" : "Export") {
                model.flushDefaults(store: store)
                store.confirmExport(model.draft)
            }
            .buttonStyle(.borderedProminent)
            .tint(EditorColor.accent)
            .controlSize(.large)
            .keyboardShortcut(.defaultAction)
        }
    }
}

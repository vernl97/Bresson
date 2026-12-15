import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Native macOS 26 export sheet matching Pixelmator Pro's clean two-column
/// form layout (right-aligned labels, full-width controls, coral-pink quality
/// slider with rounded % pill, muted summary line, and Cancel / coral-pink
/// Export footer) while keeping all Bresson export features.
struct ExportSheetView: View {
    @Bindable var store: EditorStore
    @State private var draft: WireExportSettings
    @State private var targets: [Int]
    @State private var customPresets: [WireExportPreset]
    @State private var lastCommitted: DefaultsSnapshot
    @State private var presetDraftName = ""
    @State private var isNamingPreset = false
    @State private var showPresetsAndTokens = false
    @State private var previewFileName = ""
    @State private var previewOutputDir = ""
    private let labelWidth: CGFloat = 96

    private struct DefaultsSnapshot: Equatable, Sendable {
        var settings: WireExportSettings
        var presets: [WireExportPreset]
    }

    init(store: EditorStore) {
        self.store = store
        let initialSettings = store.roll?.defaults.export ?? store.editor?.defaults.export ?? WireExportSettings()
        let initialPresets = store.roll?.defaults.presets ?? []
        _draft = State(initialValue: initialSettings)
        _targets = State(initialValue: store.roll?.export_targets ?? [])
        _customPresets = State(initialValue: initialPresets)
        _lastCommitted = State(initialValue: DefaultsSnapshot(
            settings: initialSettings, presets: initialPresets))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            destinationSection
                .padding(.horizontal, Spacing.xl)
                .padding(.top, Spacing.xl)
                .padding(.bottom, Spacing.l)

            Divider().overlay(EditorColor.cardHairline)

            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    formatSection
                    summaryLine(fileName: previewFileName, outputDir: previewOutputDir)
                    presetsDisclosure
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
        .task(id: draft) {
            let current = draft
            try? await Task.sleep(for: .milliseconds(80))
            guard !Task.isCancelled else { return }
            let preview = store.exportPreviewName(for: current)
            guard !Task.isCancelled else { return }
            previewFileName = preview?.fileName ?? ""
            previewOutputDir = preview?.outputDir ?? ""
        }
        .task(id: defaultsSnapshot) {
            let snapshot = defaultsSnapshot
            guard snapshot != lastCommitted else { return }
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            commitDefaults(snapshot)
        }
        .onDisappear { flushDefaults() }
        .accessibilityIdentifier("export-sheet")
    }

    private var defaultsSnapshot: DefaultsSnapshot {
        DefaultsSnapshot(settings: draft, presets: customPresets)
    }

    private func commitDefaults(_ snapshot: DefaultsSnapshot) {
        guard snapshot != lastCommitted else { return }
        lastCommitted = snapshot
        store.updateExportDefaults(snapshot.settings, presets: snapshot.presets)
    }

    private func flushDefaults() {
        commitDefaults(defaultsSnapshot)
    }

    private var dimensionsText: String? {
        guard let full = store.fullSize, full.count >= 2, full[0] > 0, full[1] > 0 else { return nil }
        let (fw, fh) = (Double(full[0]), Double(full[1]))
        if draft.long_edge == 0 || max(fw, fh) <= Double(draft.long_edge) {
            return "\(Int(fw)) × \(Int(fh)) px"
        }
        let scale = Double(draft.long_edge) / max(fw, fh)
        return "\(Int((fw * scale).rounded())) × \(Int((fh * scale).rounded())) px"
    }

    // MARK: - Top section (Save As / Where)

    private var destinationSection: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            formRow("Save As:") {
                TextField("{name}{suffix}", text: $draft.name_template)
                    .textFieldStyle(.roundedBorder)
                    .tint(EditorColor.accent)
                    .accessibilityLabel("File name template")
            }

            formRow("Where:") {
                HStack(spacing: Spacing.s) {
                    PixelmatorPicker(
                        selection: destinationBinding,
                        options: Self.destinations,
                        accessibilityLabel: "Destination folder"
                    )
                    if draft.output_dir == nil && draft.placement == "Subfolder" {
                        TextField("Positives", text: $draft.subfolder)
                            .textFieldStyle(.roundedBorder)
                            .frame(width: 112)
                            .help("Subfolder name")
                            .accessibilityLabel("Subfolder name")
                    } else if draft.output_dir != nil {
                        Button("Choose…") { pickCustomFolder() }
                            .buttonStyle(.bordered)
                    }
                }
            }
        }
    }

    // MARK: - Middle section (Format / Color Profile / Quality / Size)

    @ViewBuilder
    private var formatSection: some View {
        formRow("Format:") {
            PixelmatorPicker(selection: $draft.format, options: Self.formats, accessibilityLabel: "Format")
        }

        formRow("Color Profile:") {
            PixelmatorPicker(selection: $draft.space, options: Self.spaces, accessibilityLabel: "Color profile")
        }

        if draft.format == "Jpeg" {
            formRow("Quality:") {
                HStack(spacing: Spacing.s) {
                    Slider(value: $draft.jpegQualityValue, in: 1...100, step: 1)
                        .tint(EditorColor.accent)
                        .controlSize(.small)
                        .accessibilityLabel("JPEG quality")
                    Text("\(draft.jpeg_quality) %")
                        .appText(.tabularValue)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                        .frame(width: 48, height: 24)
                        .background(
                            RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                                .fill(EditorColor.controlSurface)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                                .strokeBorder(EditorColor.controlHairline, lineWidth: EditorMetrics.hairlineWidth)
                        )
                }
            }

            formRow("HDR:") {
                HStack(spacing: Spacing.s) {
                    PixelmatorToggle(isOn: $draft.hdr)
                        .accessibilityLabel("HDR gain map (ISO 21496-1)")
                    Text("Gain map (ISO 21496-1)")
                        .appText(.caption)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                        .accessibilityHidden(true)
                }
            }
        }

        if draft.format == "Tiff" {
            formRow("Options:") {
                HStack(spacing: Spacing.l) {
                    PixelmatorToggle("16-bit", isOn: $draft.sixteen_bit)
                    PixelmatorToggle("ZIP", isOn: $draft.zip_compression)
                }
            }
        }

        formRow("Size:") {
            PixelmatorPicker(selection: $draft.longEdgeValue, options: Self.longEdges, accessibilityLabel: "Export size")
        }

        formRow("Sharpening:") {
            PixelmatorPicker(selection: $draft.sharpening, options: Self.sharpenings, accessibilityLabel: "Sharpening")
        }
    }

    private func summaryLine(fileName: String, outputDir: String) -> some View {
        let folder = outputDir.isEmpty ? "" : URL(fileURLWithPath: outputDir).lastPathComponent
        let parts = [
            fileName.isEmpty ? nil : (targets.count > 1 ? "\(fileName) (+\(targets.count - 1))" : fileName),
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

    // MARK: - Presets & Tokens disclosure

    private var presetsDisclosure: some View {
        DisclosureGroup(isExpanded: $showPresetsAndTokens) {
            VStack(alignment: .leading, spacing: Spacing.s) {
                HStack(spacing: Spacing.s) {
                    PixelmatorPicker(
                        selection: presetBinding,
                        options: allPresets.map { (value: $0.name, label: $0.name) } + [(value: "", label: "Custom")]
                    )
                    if !isNamingPreset {
                        if isCurrentCustom {
                            Button("Delete") { deleteCurrentPreset() }.buttonStyle(.bordered)
                        } else {
                            Button("Save As…") {
                                presetDraftName = ""
                                isNamingPreset = true
                            }.buttonStyle(.bordered)
                        }
                    }
                }

                if isNamingPreset {
                    HStack(spacing: Spacing.s) {
                        TextField("Preset name", text: $presetDraftName)
                            .textFieldStyle(.roundedBorder)
                        Button("Save") { savePresetDraft() }
                            .buttonStyle(.borderedProminent)
                            .tint(EditorColor.accent)
                            .disabled(presetDraftName.trimmingCharacters(in: .whitespaces).isEmpty)
                        Button("Cancel") {
                            presetDraftName = ""
                            isNamingPreset = false
                        }.buttonStyle(.bordered)
                    }
                }

                LazyVGrid(columns: [GridItem(.adaptive(minimum: 68), alignment: .leading)], alignment: .leading, spacing: Spacing.xs) {
                    ForEach(Array(Self.tokens.enumerated()), id: \.offset) { _, token in
                        Button(token.token) { draft.name_template += token.token }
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

    // MARK: - Footer (Cancel + coral-pink Export)

    private var footer: some View {
        HStack(spacing: Spacing.s) {
            Spacer(minLength: 0)
            Button("Cancel") {
                flushDefaults()
                store.dismissExportDialog()
            }
            .buttonStyle(.bordered)
            .controlSize(.large)
            .keyboardShortcut(.cancelAction)
            Button(targets.count > 1 ? "Export \(targets.count)" : "Export") {
                flushDefaults()
                store.confirmExport(draft)
            }
            .buttonStyle(.borderedProminent)
            .tint(EditorColor.accent)
            .controlSize(.large)
            .keyboardShortcut(.defaultAction)
        }
    }

    // MARK: - Bindings & Helpers

    private var destinationBinding: Binding<String> {
        Binding(get: { draft.output_dir != nil ? "Custom" : draft.placement }, set: { newValue in
            switch newValue {
            case "Custom": pickCustomFolder()
            case "Subfolder", "SameFolder": draft.placement = newValue; draft.output_dir = nil
            default: break
            }
        })
    }

    private func pickCustomFolder() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.folder]
        panel.canChooseFiles = false; panel.canChooseDirectories = true; panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false; panel.prompt = "Choose"
        if let current = draft.output_dir { panel.directoryURL = URL(fileURLWithPath: current) }
        if panel.runModal() == .OK, let url = panel.url { draft.output_dir = url.path }
    }

    private var allPresets: [WireExportPreset] { store.presets.builtin_export_presets + customPresets }
    private var currentPresetName: String? {
        allPresets.first { Self.withoutDestination($0.export) == Self.withoutDestination(draft) }?.name
    }
    private var isCurrentCustom: Bool {
        guard let currentPresetName else { return false }
        return customPresets.contains { $0.name == currentPresetName }
    }
    private var presetBinding: Binding<String> {
        Binding(get: { currentPresetName ?? "" }, set: { name in
            guard let preset = allPresets.first(where: { $0.name == name }) else { return }
            var ex = preset.export
            ex.placement = draft.placement; ex.subfolder = draft.subfolder
            ex.output_dir = draft.output_dir; ex.sharpening = draft.sharpening
            draft = ex
        })
    }
    private func savePresetDraft() {
        let name = presetDraftName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        let preset = WireExportPreset(name: name, export: Self.withoutDestination(draft))
        if let index = customPresets.firstIndex(where: { $0.name == name }) { customPresets[index] = preset }
        else { customPresets.append(preset) }
        presetDraftName = ""
        isNamingPreset = false
        flushDefaults()
    }
    private func deleteCurrentPreset() {
        guard let name = currentPresetName else { return }
        customPresets.removeAll { $0.name == name }
        flushDefaults()
    }
    private static func withoutDestination(_ ex: WireExportSettings) -> WireExportSettings {
        var copy = ex
        copy.placement = "Subfolder"; copy.subfolder = "Positives"
        copy.output_dir = nil; copy.sharpening = "LeaveAsSet"
        return copy
    }

    private func formRow<Content: View>(_ label: String, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            Text(label)
                .appText(.controlLabel)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: labelWidth, alignment: .trailing)
            content()
        }
    }

    private static let formats: [(value: String, label: String)] = [("Jpeg", "JPEG"), ("Tiff", "TIFF")]
    private static let spaces: [(value: String, label: String)] = [
        ("Srgb", "sRGB"), ("AdobeRgb", "AdobeRGB"), ("ProPhoto", "ProPhoto RGB")]
    private static let sharpenings: [(value: String, label: String)] = [
        ("LeaveAsSet", "Leave As Set"), ("Off", "Off"), ("Lab", "Lab"), ("Scanner", "Scanner")]
    private static let destinations: [(value: String, label: String)] = [
        ("Subfolder", "Subfolder"), ("SameFolder", "Same Folder (Stack)"), ("Custom", "Custom Folder…")]
    private static let longEdges: [(value: Int, label: String)] = [
        (0, "Original Size"), (2000, "2000 px"), (3000, "3000 px (Lab M)"), (4500, "4500 px"), (6000, "6000 px (Lab L)")]
    private static let tokens: [(token: String, tip: String)] = [
        ("{name}", "Source file name"), ("{suffix}", "Suffix, e.g. -positive"),
        ("{n:03}", "Sequence number"), ("{stock}", "Film stock"),
        ("{iso}", "Film ISO"), ("{date}", "Scan date")]
}

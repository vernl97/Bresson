import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Native macOS sheet for exporting `store.roll.export_targets`, mirroring
/// `src/app/export_dialog/`: format/colour fields, destination with a live
/// output-path preview, and the collapsible size / file-name / presets
/// section. Edits a draft copy of the export defaults and writes changes
/// back through `store.updateExportDefaults(_:presets:)`.
struct ExportSheetView: View {
    @Bindable var store: EditorStore
    @State private var draft: WireExportSettings
    @State private var targets: [Int]
    @State private var customPresets: [WireExportPreset]
    @State private var presetDraftName: String?
    @State private var showAdvanced = false
    private let labelWidth: CGFloat = 118

    init(store: EditorStore) {
        self.store = store
        _draft = State(initialValue: store.roll?.defaults.export ?? store.editor?.defaults.export ?? WireExportSettings())
        _targets = State(initialValue: store.roll?.export_targets ?? [])
        _customPresets = State(initialValue: store.roll?.defaults.presets ?? [])
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            Text(title).appText(.panelTitle).foregroundStyle(EditorColor.foregroundPrimary)
            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    formatSection; destinationSection; advancedDisclosure
                }
            }
            .frame(maxHeight: 560)
            footer
        }
        .padding(Spacing.xl).frame(width: 480)
        .onChange(of: draft) { _, newValue in
            store.updateExportDefaults(newValue, presets: customPresets)
        }
        .accessibilityIdentifier("export-sheet")
    }

    private var title: String { targets.count == 1 ? "Export 1 image" : "Export \(targets.count) images" }
    private func previewOutputDir() -> String { store.exportPreviewName(for: draft)?.outputDir ?? "" }
    private func previewFileName() -> String { store.exportPreviewName(for: draft)?.fileName ?? "" }

    @ViewBuilder private var formatSection: some View {
        formRow("Format") { PixelmatorPicker(selection: $draft.format, options: Self.formats) }
        formRow("Colour space") { PixelmatorPicker(selection: $draft.space, options: Self.spaces) }
        if draft.format == "Jpeg" {
            PrecisionSlider(title: "Quality", value: jpegQualityBinding, in: 1...100, defaultValue: 95)
                .help("JPEG compression quality (1-100)").padding(.leading, labelWidth + Spacing.m)
            PixelmatorToggle("HDR (gain map)", isOn: $draft.hdr)
                .help("Up to two stops of extra highlight on HDR screens; other viewers show the standard image")
                .padding(.leading, labelWidth + Spacing.m)
        }
        if draft.format == "Tiff" {
            PixelmatorToggle("16-bit", isOn: $draft.sixteen_bit).padding(.leading, labelWidth + Spacing.m)
            PixelmatorToggle("ZIP compression", isOn: $draft.zip_compression).padding(.leading, labelWidth + Spacing.m)
        }
        formRow("Sharpening") {
            PixelmatorPicker(selection: $draft.sharpening, options: Self.sharpenings)
                .help("Applied to the exported file only. Leave As Set uses the frame's own setting.")
        }
    }

    @ViewBuilder private var destinationSection: some View {
        formRow("Destination") {
            PixelmatorPicker(selection: destinationBinding, options: Self.destinations)
            if draft.output_dir == nil && draft.placement == "Subfolder" {
                TextField("Positives", text: $draft.subfolder).textFieldStyle(.roundedBorder).help("Subfolder name")
            }
        }
        Text(previewOutputDir()).appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
            .lineLimit(1).truncationMode(.middle).padding(.leading, labelWidth + Spacing.m)
            .help(previewOutputDir())
    }

    /// "Custom" is a sentinel: choosing it opens the folder panel; the
    /// placement pickers clear any custom folder (egui behaviour).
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

    @ViewBuilder private var advancedDisclosure: some View {
        DisclosureGroup(isExpanded: $showAdvanced) {
            VStack(alignment: .leading, spacing: Spacing.m) {
                presetSection
                if presetDraftName != nil { presetDraftSection }
                HStack(alignment: .top, spacing: Spacing.l) {
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("Size").appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
                        PixelmatorPicker(selection: longEdgeBinding, options: Self.longEdges)
                            .help("Long edge of the exported image")
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    VStack(alignment: .leading, spacing: Spacing.xxs) {
                        Text("File name").appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
                        TextField("", text: $draft.name_template).textFieldStyle(.roundedBorder)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                tokenPills
                Text(previewFileName() + (targets.count > 1 ? ", …" : "")).appText(.caption)
                    .foregroundStyle(EditorColor.foregroundTertiary).lineLimit(1).truncationMode(.middle)
            }
            .padding(.top, Spacing.s)
        } label: {
            Text("Size, file name and presets").appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundSecondary)
        }
    }

    @ViewBuilder private var presetSection: some View {
        Text("Preset").appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
        HStack(spacing: Spacing.m) {
            PixelmatorPicker(selection: presetBinding, options: allPresets.map { (value: $0.name, label: $0.name) } + [(value: "", label: "Custom")])
            if presetDraftName == nil {
                if isCurrentCustom {
                    Button("Delete") { deleteCurrentPreset() }.buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                } else {
                    Button("Save As…") { presetDraftName = "" }.buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                }
            }
        }
    }

    @ViewBuilder private var presetDraftSection: some View {
        HStack(spacing: Spacing.m) {
            TextField("Preset name", text: Binding(get: { presetDraftName ?? "" }, set: { presetDraftName = $0 }))
                .textFieldStyle(.roundedBorder)
            Button("Save") { savePresetDraft() }.buttonStyle(PixelmatorPrimaryButtonStyle(isCompact: true))
                .disabled(presetDraftName?.trimmingCharacters(in: .whitespaces).isEmpty ?? true)
            Button("Cancel") { presetDraftName = nil }.buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
        }
    }

    private var tokenPills: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 72), alignment: .leading)], alignment: .leading, spacing: Spacing.xs) {
            ForEach(Array(Self.tokens.enumerated()), id: \.offset) { _, token in
                Button(token.token) { draft.name_template += token.token }
                    .buttonStyle(PixelmatorPillButtonStyle(isCompact: true)).help(token.tip)
            }
        }
    }

    private var footer: some View {
        HStack(spacing: Spacing.m) {
            Spacer(minLength: 0)
            Button("Cancel") { store.dismissExportDialog() }
                .buttonStyle(PixelmatorPillButtonStyle()).keyboardShortcut(.cancelAction)
            Button("Export") { store.confirmExport(draft) }
                .buttonStyle(PixelmatorPrimaryButtonStyle()).keyboardShortcut(.defaultAction)
        }
    }

    // Presets: the destination (placement/subfolder/output_dir) and the
    // sharpening override are not part of a preset (Rust `apply_to`).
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
            applyPreset(preset)
        })
    }
    private func applyPreset(_ preset: WireExportPreset) {
        var ex = preset.export
        ex.placement = draft.placement; ex.subfolder = draft.subfolder
        ex.output_dir = draft.output_dir; ex.sharpening = draft.sharpening
        draft = ex
    }
    private func savePresetDraft() {
        let name = (presetDraftName ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        let preset = WireExportPreset(name: name, export: Self.withoutDestination(draft))
        if let index = customPresets.firstIndex(where: { $0.name == name }) { customPresets[index] = preset }
        else { customPresets.append(preset) }
        presetDraftName = nil
        store.updateExportDefaults(draft, presets: customPresets)
    }
    private func deleteCurrentPreset() {
        guard let name = currentPresetName else { return }
        customPresets.removeAll { $0.name == name }
        store.updateExportDefaults(draft, presets: customPresets)
    }
    private static func withoutDestination(_ ex: WireExportSettings) -> WireExportSettings {
        var copy = ex
        copy.placement = "Subfolder"; copy.subfolder = "Positives"
        copy.output_dir = nil; copy.sharpening = "LeaveAsSet"
        return copy
    }

    private var jpegQualityBinding: Binding<Double> {
        Binding(get: { Double(draft.jpeg_quality) }, set: { draft.jpeg_quality = UInt8(min(max($0.rounded(), 1), 100)) })
    }
    private var longEdgeBinding: Binding<Int> {
        Binding(get: { Int(draft.long_edge) }, set: { draft.long_edge = UInt32(max(0, $0)) })
    }
    private func formRow<Content: View>(_ label: String, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            Text(label).appText(.controlLabel).foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: labelWidth, alignment: .leading)
            content()
        }
    }

    // Option lists: Wire variant names + labels.
    private static let formats: [(value: String, label: String)] = [("Jpeg", "JPG"), ("Tiff", "TIF")]
    private static let spaces: [(value: String, label: String)] = [
        ("Srgb", "sRGB"), ("AdobeRgb", "AdobeRGB"), ("ProPhoto", "ProPhoto")]
    private static let sharpenings: [(value: String, label: String)] = [
        ("LeaveAsSet", "Leave As Set"), ("Off", "Off"), ("Lab", "Lab"), ("Scanner", "Scanner")]
    private static let destinations: [(value: String, label: String)] = [
        ("Subfolder", "Subfolder"), ("SameFolder", "Same folder (stack)"), ("Custom", "Custom folder…")]
    private static let longEdges: [(value: Int, label: String)] = [
        (0, "Full size"), (2000, "2000 px"), (3000, "3000 px (lab M)"), (4500, "4500 px"), (6000, "6000 px (lab L)")]
    private static let tokens: [(token: String, tip: String)] = [
        ("{name}", "Source file name"), ("{suffix}", "The suffix, e.g. -positive"),
        ("{n:03}", "Position in the export: 001, 002, …"), ("{stock}", "Film stock"),
        ("{iso}", "Film ISO"), ("{date}", "Scan date")]
}

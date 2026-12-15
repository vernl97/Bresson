import AppKit
import Observation
import UniformTypeIdentifiers

/// Editable state for `ExportSheetView`: export settings, targets, custom
/// presets, destination/preset selection logic, and cached preset lookup.
@MainActor
@Observable
final class ExportDraft {
    var draft: WireExportSettings {
        didSet { refreshPresetLookup() }
    }

    var targets: [Int]

    var customPresets: [WireExportPreset] {
        didSet { refreshPresetLookup() }
    }

    private(set) var lastCommitted: DefaultsSnapshot
    var presetDraftName = ""
    var isNamingPreset = false
    var showPresetsAndTokens = false
    var previewFileName = ""
    var previewOutputDir = ""

    private var builtinPresets: [WireExportPreset]

    /// Cached preset catalog plus lookup results, refreshed whenever the
    /// draft settings or preset lists change.
    private(set) var allPresets: [WireExportPreset] = []
    private(set) var presetOptions: [(value: String, label: String)] = []
    private(set) var currentPresetName: String?
    private(set) var isCurrentCustom = false

    init(store: EditorStore) {
        let initialSettings = store.roll?.defaults.export ?? store.editor?.defaults.export ?? WireExportSettings()
        let initialPresets = store.roll?.defaults.presets ?? []
        draft = initialSettings
        targets = store.roll?.export_targets ?? []
        customPresets = initialPresets
        lastCommitted = DefaultsSnapshot(settings: initialSettings, presets: initialPresets)
        builtinPresets = store.presets.builtin_export_presets
        refreshPresetLookup()
    }

    var defaultsSnapshot: DefaultsSnapshot {
        DefaultsSnapshot(settings: draft, presets: customPresets)
    }

    func updateBuiltinPresets(_ presets: [WireExportPreset]) {
        guard presets != builtinPresets else { return }
        builtinPresets = presets
        refreshPresetLookup()
    }

    // MARK: - Destination selection

    var destinationSelection: String {
        get { draft.output_dir != nil ? "Custom" : draft.placement }
        set {
            switch newValue {
            case "Custom": pickCustomFolder()
            case "Subfolder", "SameFolder":
                draft.placement = newValue
                draft.output_dir = nil
            default: break
            }
        }
    }

    func pickCustomFolder() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.folder]
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Choose"
        if let current = draft.output_dir { panel.directoryURL = URL(fileURLWithPath: current) }
        if panel.runModal() == .OK, let url = panel.url { draft.output_dir = url.path }
    }

    // MARK: - Preset selection & management

    var presetSelection: String {
        get { currentPresetName ?? "" }
        set {
            guard let preset = allPresets.first(where: { $0.name == newValue }) else { return }
            var ex = preset.export
            ex.placement = draft.placement
            ex.subfolder = draft.subfolder
            ex.output_dir = draft.output_dir
            ex.sharpening = draft.sharpening
            draft = ex
        }
    }

    func savePresetDraft(store: EditorStore) {
        let name = presetDraftName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        let preset = WireExportPreset(name: name, export: Self.withoutDestination(draft))
        if let index = customPresets.firstIndex(where: { $0.name == name }) {
            customPresets[index] = preset
        } else {
            customPresets.append(preset)
        }
        presetDraftName = ""
        isNamingPreset = false
        flushDefaults(store: store)
    }

    func deleteCurrentPreset(store: EditorStore) {
        guard let name = currentPresetName else { return }
        customPresets.removeAll { $0.name == name }
        flushDefaults(store: store)
    }

    // MARK: - Defaults persistence

    func commitDefaults(_ snapshot: DefaultsSnapshot, store: EditorStore) {
        guard snapshot != lastCommitted else { return }
        lastCommitted = snapshot
        store.updateExportDefaults(snapshot.settings, presets: snapshot.presets)
    }

    func flushDefaults(store: EditorStore) {
        commitDefaults(defaultsSnapshot, store: store)
    }

    // MARK: - Helpers

    private func refreshPresetLookup() {
        let presets = builtinPresets + customPresets
        allPresets = presets
        presetOptions = presets.map { (value: $0.name, label: $0.name) } + [(value: "", label: "Custom")]
        let name = presets.first { Self.withoutDestination($0.export) == Self.withoutDestination(draft) }?.name
        currentPresetName = name
        isCurrentCustom = name.map { current in customPresets.contains { $0.name == current } } ?? false
    }

    private static func withoutDestination(_ ex: WireExportSettings) -> WireExportSettings {
        var copy = ex
        copy.placement = "Subfolder"; copy.subfolder = "Positives"
        copy.output_dir = nil; copy.sharpening = "LeaveAsSet"
        return copy
    }
}

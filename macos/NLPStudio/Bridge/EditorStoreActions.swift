import AppKit
import Foundation

private struct CommitEditAction: Encodable {
    var kind = "commit_edit"
    var index: Int
    var settings: WireSettings
}

private struct PasteEditToAction: Encodable {
    var kind = "paste_edit_to"
    var indices: [Int]
    var settings: WireSettings
}

private struct ConfirmConvertDialogAction: Encodable {
    var kind = "confirm_convert_dialog"
    var dialog: WireConvertDialog
}

private struct ConfirmExportAction: Encodable {
    var kind = "confirm_export"
    var targets: [Int]
    var settings: WireExportSettings
}

private struct UpdateExportDefaultsAction: Encodable {
    var kind = "update_export_defaults"
    var settings: WireExportSettings
    var presets: [WireExportPreset]
}

private struct UpdateFrameMetadataAction: Encodable {
    var kind = "update_frame_metadata"
    var index: Int
    var metadata: WireFilmMetadata
}

extension EditorStore {
    // MARK: Open / navigation

    func openPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.canCreateDirectories = false
        panel.prompt = "Open"
        panel.message = "Select photos to open as tabs, or a folder to open as a roll."
        let start = roll?.defaults.last_folder ?? roll?.folder
        if let start { panel.directoryURL = URL(fileURLWithPath: start) }
        guard panel.runModal() == .OK, !panel.urls.isEmpty else { return }
        openPaths(panel.urls)
    }

    /// Welcome-screen action: pick one or more photos to open as tabs.
    func openPhotosPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        panel.canCreateDirectories = false
        panel.prompt = "Open"
        panel.message = "Select photos to open as tabs."
        if let start = openPanelDirectory { panel.directoryURL = start }
        guard panel.runModal() == .OK, !panel.urls.isEmpty else { return }
        openPaths(panel.urls)
    }

    /// Welcome-screen action: pick an existing folder of scans as a roll.
    func openFolderPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.canCreateDirectories = false
        panel.prompt = "Open"
        panel.message = "Select a folder of scans to open as a film roll."
        if let start = openPanelDirectory { panel.directoryURL = start }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        openPaths([url])
    }

    /// Welcome-screen action: choose or create a folder and open it as a new
    /// roll. The folder starts beside the last opened roll.
    func newRollPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.canCreateDirectories = true
        panel.prompt = "Open"
        panel.title = "New Film Roll"
        panel.message = "Choose or create a folder for the new roll."
        if let start = newRollDirectory { panel.directoryURL = start }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        openPaths([url])
    }

    private var openPanelDirectory: URL? {
        guard let path = roll?.defaults.last_folder, !path.isEmpty,
              FileManager.default.fileExists(atPath: path)
        else { return nil }
        return URL(fileURLWithPath: path, isDirectory: true)
    }

    private var newRollDirectory: URL? {
        guard let last = openPanelDirectory else { return nil }
        let parent = last.deletingLastPathComponent()
        return FileManager.default.fileExists(atPath: parent.path) ? parent : last
    }

    /// Several photos open together as tabs; anything involving a folder is
    /// a roll (or a single photo, which replaces the window's contents).
    func openPaths(_ urls: [URL]) {
        guard !urls.isEmpty else { return }
        if urls.count == 1 {
            let url = urls[0]
            documentTabs = []
            if isDirectory(url) {
                send("open_folder", ["dir": url.path])
            } else {
                send("open_files", ["files": [url.path]])
            }
            return
        }
        if let folder = urls.first(where: isDirectory) {
            documentTabs = []
            send("open_folder", ["dir": folder.path])
            return
        }
        openDocuments(urls)
    }

    private func isDirectory(_ url: URL) -> Bool {
        (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true
    }

    func selectFrame(_ index: Int) {
        send("open_editor", ["index": index, "retry_if_failed": false])
    }

    func stepFrame(_ delta: Int) {
        guard let current = activeIndex, delta != 0 else { return }
        send("goto_frame", ["current": current, "delta": delta])
    }

    // MARK: Edit transactions

    func beginEdit() {
        guard let idx = activeIndex else { return }
        isEditTransactionActive = true
        send("begin_edit", ["index": idx])
    }

    func previewSettings(_ mutate: (inout WireSettings) -> Void) {
        guard let idx = activeIndex else { return }
        var s = settings
        mutate(&s)
        guard s != settings else { return }
        settings = s
        isDraggingEdit = true
        guard bridge.dispatch(PreviewEditAction(index: idx, settings: s)) else { return }
        settlePreviewEdit()
        noteEdited()
    }

    func commitSettings(_ mutate: (inout WireSettings) -> Void) {
        guard let idx = activeIndex else { return }
        var s = settings
        mutate(&s)
        guard s != settings else { return }
        settings = s
        sendAction(CommitEditAction(index: idx, settings: s))
        isEditTransactionActive = false
        isDraggingEdit = false
        noteEdited()
    }

    func commitCurrentSettings() {
        guard let idx = activeIndex else { return }
        sendAction(CommitEditAction(index: idx, settings: settings))
        isEditTransactionActive = false
        isDraggingEdit = false
        noteEdited()
    }

    func cancelEdit() {
        isEditTransactionActive = false
        isDraggingEdit = false
        send("cancel_edit")
    }

    // MARK: Resets, clipboard, defaults

    func resetSection(_ section: String) {
        guard let idx = activeIndex else { return }
        send("reset_section", ["index": idx, "section": Self.normalizeSection(section)])
    }

    func resetAllEdits() {
        guard let idx = activeIndex else { return }
        send("reset_edits", ["index": idx])
        noteEdited()
    }

    func copyFromLast() {
        guard let idx = activeIndex, let frame = editor?.frame else { return }
        let candidate = previousEditSettings
            ?? (lastEditedPath != frame.path ? lastEditedSettings : nil)
        guard let candidate else { return }
        sendAction(PasteEditToAction(indices: [idx], settings: candidate))
    }

    func copySettings() {
        send("copy_settings")
    }

    func pasteSettings() {
        if let idx = editor?.index {
            send("paste_settings_to", ["indices": [idx]])
        } else {
            send("paste_settings")
        }
    }

    func pasteSettingsToAll() {
        let indices = Array(roll?.frames.indices ?? 0..<0)
        guard !indices.isEmpty else { return }
        send("paste_settings_to", ["indices": indices])
    }

    func saveAsDefault() {
        guard let idx = activeIndex else { return }
        send("save_as_default", ["index": idx])
    }

    func applyDefault() {
        guard let idx = activeIndex else { return }
        send("apply_default", ["index": idx])
        noteEdited()
    }

    // MARK: History, flags, geometry

    func undo() {
        if let path = editor?.frame.path {
            send("undo_frame", ["path": path])
        } else {
            send("undo")
        }
    }

    func redo() {
        if let path = editor?.frame.path {
            send("redo_frame", ["path": path])
        } else {
            send("redo")
        }
    }

    func setFlag(_ flag: String) {
        guard let idx = activeIndex else { return }
        send("flag_frame", ["index": idx, "flag": Self.normalizeFlag(flag)])
    }

    func setFlag(_ flag: WireFlag) {
        setFlag(flag.rawValue)
    }

    func toggleFlag(_ flag: String) {
        let target = Self.normalizeFlag(flag)
        let current = editor?.frame.flag.rawValue ?? "None"
        setFlag(current == target ? "None" : target)
    }

    func rotate(clockwise: Bool) {
        if activeTool == .crop {
            cropTransform(clockwise: clockwise)
            return
        }
        guard let idx = activeIndex else { return }
        send("rotate_frame", ["index": idx, "clockwise": clockwise])
        bridge.invalidatePreview()
        refreshPreviewIfNeeded(force: true)
    }

    func flipHorizontal() {
        if activeTool == .crop {
            cropTransform(clockwise: nil)
            return
        }
        guard let idx = activeIndex else { return }
        send("flip_frame_horizontal", ["index": idx])
        bridge.invalidatePreview()
        refreshPreviewIfNeeded(force: true)
    }

    // MARK: Convert

    /// Targets: the open frame in the editor, else the roll selection.
    func convertTargets() -> [Int] {
        if let idx = editor?.index { return [idx] }
        if let selected = roll?.selected, !selected.isEmpty { return selected }
        if let idx = roll?.active { return [idx] }
        return roll?.shown ?? []
    }

    func openConvertDialog() {
        let targets = convertTargets()
        guard !targets.isEmpty else { return }
        let first = targets[0]
        let asRoll: Bool
        if let roll, roll.frames.indices.contains(first) {
            asRoll = roll.frames[first].is_roll
        } else {
            asRoll = false
        }
        send("open_convert_dialog", ["targets": targets, "as_roll": asRoll])
    }

    func confirmConvertDialog(_ dialog: WireConvertDialog) {
        sendAction(ConfirmConvertDialogAction(dialog: dialog))
    }

    func dismissConvertDialog() {
        send("dismiss_convert_dialog")
    }

    func unconvertCurrent() {
        guard let idx = activeIndex else { return }
        send("unconvert", ["indices": [idx]])
    }

    func unconvert() {
        unconvertCurrent()
    }

    func continueExposureVariance() {
        send("continue_exposure_variance")
    }

    func dismissExposurePrompt() {
        send("dismiss_exposure_prompt")
    }

    // MARK: Export

    /// Non-allocating emptiness check matching `exportTargets()`.
    var hasExportTargets: Bool {
        if let targets = roll?.export_targets { return !targets.isEmpty }
        if editor?.index != nil { return true }
        if let selected = roll?.selected, !selected.isEmpty { return true }
        guard let roll else { return false }
        return roll.shown.contains { idx in
            !roll.frames.indices.contains(idx) || roll.frames[idx].flag != .reject
        }
    }

    func exportTargets() -> [Int] {
        if let targets = roll?.export_targets { return targets }
        if let idx = editor?.index { return [idx] }
        if let selected = roll?.selected, !selected.isEmpty { return selected }
        return (roll?.shown ?? []).filter { idx in
            guard let roll, roll.frames.indices.contains(idx) else { return true }
            return roll.frames[idx].flag != .reject
        }
    }

    func openExportDialog() {
        let targets = exportTargets()
        guard !targets.isEmpty else { return }
        send("open_export_dialog", ["targets": targets])
    }

    func confirmExport(_ settings: WireExportSettings) {
        sendAction(ConfirmExportAction(targets: exportTargets(), settings: settings))
    }

    func dismissExportDialog() {
        send("dismiss_export_dialog")
    }

    func updateExportDefaults(_ settings: WireExportSettings, presets: [WireExportPreset]) {
        sendAction(UpdateExportDefaultsAction(settings: settings, presets: presets))
    }

    func exportPreviewName(for settings: WireExportSettings) -> (fileName: String, outputDir: String)? {
        guard let idx = activeIndex else { return nil }
        return bridge.exportPreviewName(index: idx, settings: settings)
    }

    // MARK: Film metadata / roll

    func updateMetadata(_ meta: WireFilmMetadata) {
        guard let idx = activeIndex else { return }
        sendAction(UpdateFrameMetadataAction(index: idx, metadata: meta))
    }

    func applyMetadataToRoll() {
        guard let idx = activeIndex else { return }
        send("apply_metadata_to_roll", ["index": idx])
    }

    func openRollDialog() {
        guard let folder = roll?.folder else { return }
        send("open_roll_dialog", ["dir": folder, "new": false])
    }
}

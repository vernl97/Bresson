import Foundation

/// Sibling-view compatibility aliases for `EditorStore`: labelled
/// variants and thin forwards onto the contract methods in
/// EditorStoreActions.swift / EditorStoreTools.swift.
extension EditorStore {
    /// Labelled-by variant used by EditorCommands (`stepFrame(by:)`).
    func stepFrame(by delta: Int) {
        stepFrame(delta)
    }

    func toggleFlag(_ flag: WireFlag) {
        toggleFlag(flag.rawValue)
    }

    func resetEdits() {
        resetAllEdits()
    }

    func rotateFrame(clockwise: Bool) {
        rotate(clockwise: clockwise)
    }

    func flipFrameHorizontal() {
        flipHorizontal()
    }

    /// Export with explicit targets (ExportSheetView); the plain
    /// `confirmExport(_:)` uses the store's current export targets.
    func confirmExport(targets: [Int], settings: WireExportSettings) {
        guard let dict = bridge.jsonObject(settings) else { return }
        send("confirm_export", ["targets": targets, "settings": dict])
    }

    /// Labelled-first-argument variant (ExportSheetView calls).
    func updateExportDefaults(settings: WireExportSettings, presets: [WireExportPreset]) {
        updateExportDefaults(settings, presets: presets)
    }

    func openScanOrFolder() {
        openPanel()
    }

    func openDroppedFiles(_ urls: [URL]) {
        openPaths(urls)
    }

    /// Retry loading the open editor frame's source after a failure.
    func retryLoad() {
        guard let idx = editor?.index ?? roll?.active else { return }
        send("open_editor", ["index": idx, "retry_if_failed": true])
    }
}

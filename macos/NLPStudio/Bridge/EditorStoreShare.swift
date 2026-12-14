import AppKit
import Foundation

extension EditorStore {
    /// Export the current targets to a fresh temp folder and hand the files
    /// to the standard macOS share picker once the background export finishes.
    func shareExport(anchor: NSView?) {
        let targets = exportTargets()
        guard !targets.isEmpty, !pendingShare else { return }
        let base = roll?.defaults.export ?? editor?.defaults.export ?? WireExportSettings()
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("NLPStudioShare-\(UUID().uuidString)", isDirectory: true)
        var ex = base
        ex.output_dir = dir.path
        ex.name_template = "{name}"
        guard let dict = bridge.jsonObject(ex) else { return }
        shareAnchorView = anchor
        pendingShare = true
        send("share_export", ["targets": targets, "settings": dict])
    }

    func handleShareExported(_ event: WireSessionEvent) {
        let wasPending = pendingShare
        pendingShare = false
        let paths = event.paths ?? []
        guard wasPending, !paths.isEmpty else { return }
        let anchor = shareAnchorView?.window != nil ? shareAnchorView : nil
        let view = anchor ?? NSApp.keyWindow?.contentView
        shareAnchorView = nil
        guard let view else { return }
        let urls = paths.map { URL(fileURLWithPath: $0) }
        let picker = NSSharingServicePicker(items: urls)
        sharePicker = picker
        let rect = anchor?.bounds ?? NSRect(x: view.bounds.midX, y: view.bounds.midY, width: 1, height: 1)
        picker.show(relativeTo: rect, of: view, preferredEdge: .minY)
    }
}

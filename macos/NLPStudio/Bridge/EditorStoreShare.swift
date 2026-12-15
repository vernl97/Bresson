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
            .appending(path: "NLPStudioShare-\(UUID().uuidString)", directoryHint: .isDirectory)
        var ex = base
        ex.output_dir = dir.path
        ex.name_template = "{name}"
        guard let dict = bridge.jsonObject(ex) else { return }
        shareAnchorView = anchor
        pendingShare = true
        let action: [String: Any] = ["kind": "share_export", "targets": targets, "settings": dict]
        guard bridge.dispatch(action) else {
            pendingShare = false
            shareAnchorView = nil
            return
        }
        settleAfterDispatch()
    }

    func handleShareExported(_ event: WireSessionEvent) {
        let wasPending = pendingShare
        pendingShare = false
        guard wasPending else { return }
        if let error = event.error, !error.isEmpty {
            toastItems.append(ToastItem(kind: .error, title: "Share failed", message: error))
        }
        let paths = event.paths ?? []
        guard !paths.isEmpty else {
            shareAnchorView = nil
            return
        }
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

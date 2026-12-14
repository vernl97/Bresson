import AppKit
import Foundation

/// The macOS services available to the Export menu's share section.
@MainActor
enum ExportShareServices {
    static let all: [NSSharingService] = {
        let placeholder = NSImage(size: NSSize(width: 64, height: 64))
        return NSSharingService.sharingServices(forItems: [placeholder])
    }()
}

extension EditorStore {
    /// Export the current targets to a fresh temp folder and hand the files
    /// to the chosen macOS share service once the background export finishes.
    func shareExport(serviceTitle: String) {
        let targets = exportTargets()
        guard !targets.isEmpty, pendingShareTitle == nil else { return }
        let base = roll?.defaults.export ?? editor?.defaults.export ?? WireExportSettings()
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("NLPStudioShare-\(UUID().uuidString)", isDirectory: true)
        var ex = base
        ex.output_dir = dir.path
        ex.name_template = "{name}"
        guard let dict = bridge.jsonObject(ex) else { return }
        pendingShareTitle = serviceTitle
        send("share_export", ["targets": targets, "settings": dict])
    }

    func handleShareExported(_ event: WireSessionEvent) {
        let title = pendingShareTitle
        pendingShareTitle = nil
        let paths = event.paths ?? []
        guard let title, !paths.isEmpty else { return }
        let urls = paths.map { URL(fileURLWithPath: $0) }
        let services = NSSharingService.sharingServices(forItems: urls)
        guard let service = services.first(where: { $0.title == title }),
              service.canPerform(withItems: urls) else { return }
        service.perform(withItems: urls)
    }
}

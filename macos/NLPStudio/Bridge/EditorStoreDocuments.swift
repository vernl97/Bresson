import Foundation

/// Document tabs: opening several photos at once puts them in one window,
/// one tab each, with the first photo in the editor. The session already
/// loads the files as its frame list; tabs are the UI over those frames.
@MainActor
extension EditorStore {
    /// Whether the open files are a set of documents rather than a roll.
    var isTabbedDocuments: Bool { documentTabs.count > 1 }

    /// The path of the tab that matches the frame in the editor.
    var activeDocumentPath: String? { editor?.frame.path }

    /// Open `urls` together as tabs, the first photo in the editor.
    func openDocuments(_ urls: [URL]) {
        guard !urls.isEmpty else { return }
        var seen = Set<String>()
        let files = urls.filter { seen.insert($0.path).inserted }
        send("open_files", ["files": files.map(\.path)])
        // The session drops unsupported files; keep only tabs it loaded.
        let loaded = Set(roll?.frames.map(\.path) ?? [])
        documentTabs = files
            .filter { loaded.contains($0.path) }
            .map { EditorDocumentTab(url: $0) }
        guard !documentTabs.isEmpty else { return }
        send("open_editor", ["index": 0, "retry_if_failed": false])
    }

    /// Bring the tab's photo back into the editor (also from the roll grid).
    func selectDocumentTab(_ tab: EditorDocumentTab) {
        guard let index = roll?.frames.firstIndex(where: { $0.path == tab.path }),
              editor?.index != index
        else { return }
        send("open_editor", ["index": index, "retry_if_failed": false])
    }
}

import Foundation

/// One photo opened as a document tab in the shared editor window.
///
/// Tabs exist only for several photos opened together (multi-select or a
/// multi-file drop); a folder of scans stays a roll with its filmstrip and
/// grid. `path` doubles as the identity: the session's frames are keyed by
/// the same absolute source path.
struct EditorDocumentTab: Identifiable, Equatable, Sendable {
    let path: String
    let name: String

    var id: String { path }

    init(url: URL) {
        path = url.path
        name = url.lastPathComponent
    }
}

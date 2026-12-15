import Foundation

struct CommitEditAction: Encodable {
    var kind = "commit_edit"
    var index: Int
    var settings: WireSettings
}

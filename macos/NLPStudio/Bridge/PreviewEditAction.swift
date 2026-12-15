import Foundation

struct PreviewEditAction: Encodable {
    var kind = "preview_edit"
    var index: Int
    var settings: WireSettings
}

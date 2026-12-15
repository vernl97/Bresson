import Foundation

struct PasteEditToAction: Encodable {
    var kind = "paste_edit_to"
    var indices: [Int]
    var settings: WireSettings
}

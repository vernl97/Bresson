import Foundation

struct ConfirmExportAction: Encodable {
    var kind = "confirm_export"
    var targets: [Int]
    var settings: WireExportSettings
}

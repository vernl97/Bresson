import Foundation

struct UpdateExportDefaultsAction: Encodable {
    var kind = "update_export_defaults"
    var settings: WireExportSettings
    var presets: [WireExportPreset]
}

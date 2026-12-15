import Foundation

/// Last-committed export defaults snapshot used to debounce persistence.
struct DefaultsSnapshot: Equatable, Sendable {
    var settings: WireExportSettings
    var presets: [WireExportPreset]
}

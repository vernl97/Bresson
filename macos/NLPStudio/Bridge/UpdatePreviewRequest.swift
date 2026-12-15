import Foundation

struct UpdatePreviewRequest: Encodable {
    var index: Int
    var dragging: Bool
    var cropping: Bool
    var before: Bool
    var split: Bool
    var clip_shadows: Bool
    var clip_highlights: Bool
    var gpu: Bool
    var override_settings: WireSettings?
}

import Foundation

extension HealToolState {
    /// Slider-facing `Double` mirror of the `Float` visualisation level.
    var visualizeLevelDouble: Double {
        get { Double(visualizeLevel) }
        set { visualizeLevel = Float(newValue) }
    }
}

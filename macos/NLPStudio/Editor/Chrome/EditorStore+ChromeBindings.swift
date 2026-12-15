import Foundation

extension EditorStore {
    /// Slider-facing zoom binding that routes writes through `setZoom`.
    var zoomValue: Double {
        get { zoom }
        set { setZoom(newValue) }
    }

    /// Toggle-facing mirror of `showNegatives` that routes changes through
    /// `toggleShowNegatives` (which ticks the session).
    var showNegativesValue: Bool {
        get { showNegatives }
        set {
            if newValue != showNegatives { toggleShowNegatives() }
        }
    }
}

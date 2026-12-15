import Foundation

// Modal/sheet-facing writable properties on `EditorStore` so sheets and
// menu commands can bind with `$store.x` instead of closure `Binding`s.

extension EditorStore {
    var rollAnalysisEnabled: Bool {
        get { settings.use_roll }
        set { commitSettings { $0.use_roll = newValue } }
    }

    var rollAnalysisMode: String {
        get { settings.roll_mode }
        set { commitSettings { $0.roll_mode = newValue } }
    }

    var negativesMenuShown: Bool {
        get { showNegatives }
        set {
            guard showNegatives != newValue else { return }
            toggleShowNegatives()
        }
    }
}

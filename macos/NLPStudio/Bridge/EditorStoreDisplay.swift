import AppKit
import Foundation

extension EditorStore {
    // MARK: Convenience computed properties

    /// Filmstrip sidebar as rendered by `EditorShellView`: toggled on
    /// and the roll has frames to show.
    var isFilmstripVisible: Bool { showFilmstrip && hasRollFrames }

    var activeIndex: Int? { editor?.index ?? roll?.active }
    /// Non-optional index for views that assume an open frame.
    var currentIndex: Int { activeIndex ?? 0 }

    var fileName: String { editor?.frame.name ?? "" }
    var rollName: String? { roll?.roll_name }

    var filmStockLabel: String {
        let own = editor?.frame.metadata.film_stock.trimmingCharacters(in: .whitespaces)
        if let own, !own.isEmpty { return own }
        let rollStock = roll?.roll_info?.metadata.film_stock.trimmingCharacters(in: .whitespaces)
        if let rollStock, !rollStock.isEmpty { return rollStock }
        return "Add film stock"
    }

    var filmStockName: String { filmStockLabel }

    var toneProfileName: String {
        Self.toneProfileLabels[settings.tone_profile] ?? settings.tone_profile
    }

    private static let toneProfileLabels: [String: String] = [
        "Logarithmic": "Cinematic - Log", "LogarithmicRich": "Cinematic - Rich",
        "LogarithmicFlat": "Cinematic - Flat", "Standard": "Print - Standard",
        "AllSoft": "Print - Soft", "AllHard": "Print - Hard",
        "HighlightHard": "Print - Highlight Hard", "HighlightSoft": "Print - Highlight Soft",
        "ShadowHard": "Print - Shadow Hard", "ShadowSoft": "Print - Shadow Soft",
        "Linear": "Linear", "LinearGamma": "Linear + Gamma",
        "LinearDeep": "Linear + Deep", "LinearFlat": "Linear + Flat",
    ]

    /// Full-resolution size over the editor preview size (1 = already full).
    var fullScaleFactor: Double {
        guard let src = editor?.source_size, let full = editor?.full_size,
              src.count >= 1, full.count >= 1, src[0] > 0 else { return 1 }
        return Double(full[0]) / Double(src[0])
    }

    func sectionModified(_ section: String) -> Bool {
        modifiedSections.contains(Self.normalizeSection(section))
    }

    /// Alias used by the toolbar (`$store.showShortcuts`).
    var showShortcuts: Bool {
        get { showShortcutsSheet }
        set { showShortcutsSheet = newValue }
    }

    /// Alias for `cropState.gridMode` (canvas HUD picker binding).
    var cropGridMode: CropGridMode {
        get { cropState.gridMode }
        set { cropState.gridMode = newValue }
    }

    /// Committed heal spots (`settings.heal`); assigning commits one edit.
    var healSpots: [WireHealSpot] {
        get { settings.heal }
        set { commitSettings { $0.heal = newValue } }
    }

    /// Committed burn strokes (`settings.burn`); assigning commits one edit.
    var burnStrokes: [WireBurnStroke] {
        get { settings.burn }
        set { commitSettings { $0.burn = newValue } }
    }

    /// The stroke being painted (mirrors `pendingBurnStroke`).
    var burnPendingStroke: WireBurnStroke? {
        get { pendingBurnStroke }
        set {
            pendingBurnStroke = newValue
            refreshPreviewIfNeeded(force: true)
        }
    }
}

import AppKit
import Foundation
import Observation
import SwiftUI

/// `@MainActor` editor state: owns the FFI bridge, mirrors the latest
/// roll/editor snapshots, and translates UI intents into session
/// `Action` JSON (src/session/action.rs). `settings` is the live-edited
/// mirror of the open frame; slider drags go begin → preview → commit.
@Observable
@MainActor
final class EditorStore {
    var roll: WireRollSnapshot?
    var editor: WireEditorSnapshot?
    var presets: WirePresetsCatalog = WirePresetsCatalog()
    var settings: WireSettings = WireSettings.defaultSettings

    var activeTool: EditorTool = .adjust
    var pickingFilmBase: Bool = false
    var cropState = CropToolState()
    var healState = HealToolState()
    var burnState = BurnToolState()
    var colorTab: ColorToneTab = .midtones

    /// Individual photos opened together, shown as tabs under the toolbar.
    var documentTabs: [EditorDocumentTab] = []

    var showInspector = true
    var showFilmstrip = false
    var showBefore = false
    var showSplit = false
    var splitPosition: Double = 0.5
    var showShadowClipping = false
    var showHighlightClipping = false
    var showClipping: Bool { showShadowClipping || showHighlightClipping }
    var showInfo = false
    var showPrintCurves = false
    var showFilmSheet = false
    var showShortcutsSheet = false

    // Roll View (thumbnail grid) UI state.
    var thumbSize: Double = 180 // clamped 110...340 by setThumbSize
    var showNegatives: Bool = false
    var quickLookIndex: Int? = nil
    var gridColumns: Int = 6

    var zoom: Double = 1.0 // 1.0 = Fit; 0.25...8.0
    /// Photo centre offset from the fitted centre. Ignored at fit (the photo
    /// is pinned dead-centre); once zoomed in, free and unclamped like
    /// Pixelmator.
    var panOffset: CGSize = .zero
    var lastImageRect: CGRect = .zero
    var readoutText: String? = nil
    /// Last cursor position over the image, normalised (canvas tracking).
    var cursorUV: CGPoint? = nil

    var metalNeg: MetalNegInput?
    var metalView: MetalViewInput?
    var metalLocal: MetalLocalInput?
    var metalBeforeView: MetalViewInput?
    var metalBeforeLocal: MetalLocalInput?
    var metalOverlay: MetalRgbaOverlayInput?
    /// CPU fallback when no GPU buffers are installed (parity renders).
    var cpuPreviewImage: NSImage?

    var thumbImages: [UInt64: NSImage] = [:]
    var toastItems: [ToastItem] = []

    let bridge: NlpBridge

    // Internal bookkeeping (shared with EditorStoreTools.swift).
    var isEditTransactionActive = false
    var isDraggingEdit = false
    var didFlushOnClose = false
    var lastEditedPath: String?
    var lastEditedSettings: WireSettings?
    var previousEditSettings: WireSettings?
    var cpuPreviewImageId: UInt64?
    var lastToastSignature: [WireToast] = []
    /// True while a temp export for the share picker is running.
    var pendingShare = false
    @ObservationIgnored weak var shareAnchorView: NSView?
    @ObservationIgnored var sharePicker: NSSharingServicePicker?
    @ObservationIgnored var dirtyPreviewRetryTask: Task<Void, Never>?
    @ObservationIgnored var lastRollSnapshotRevision: UInt64?
    @ObservationIgnored var lastEditorSnapshotStamp: SessionSnapshotStamp?
    /// Thumbnail ids currently requested by visible views (grid viewport,
    /// filmstrip, Quick Look, welcome covers). Off-screen thumbnails stay in
    /// the Rust registry until their view asks for them.
    @ObservationIgnored var requestedThumbnailIds: Set<UInt64> = []

    init(openPath: String? = nil, configDir: String? = nil) {
        bridge = NlpBridge(configDir: configDir, openPath: openPath)
        presets = bridge.presetsCatalog() ?? WirePresetsCatalog()
        bridge.onWake = { [weak self] in self?.tick() }
        tick()
    }

    /// App-entry convenience (NLPStudioApp passes the CLI argument).
    convenience init(initialPath: String?) {
        self.init(openPath: initialPath, configDir: nil)
    }

    // MARK: Convenience computed properties

    var hasOpenFrame: Bool { editor != nil }
    var hasOpenRoll: Bool { roll?.folder != nil || !(roll?.frames.isEmpty ?? true) }
    var activeIndex: Int? { editor?.index ?? roll?.active }
    /// Non-optional index for views that assume an open frame.
    var currentIndex: Int { activeIndex ?? 0 }
    var isConverted: Bool { editor?.frame.converted ?? false }
    var analysisStale: Bool { editor?.analysis_stale ?? false }

    var frameTitle: String {
        if let editor { return editor.frame.name }
        if hasOpenRoll { return rollName ?? "Roll" }
        if let idx = roll?.active, roll!.frames.indices.contains(idx) {
            return roll!.frames[idx].name
        }
        return "No image"
    }

    var fileName: String { editor?.frame.name ?? "" }
    var rollName: String? { roll?.roll_name }

    var frameSubtitle: String {
        if editor == nil, hasOpenRoll {
            let count = roll?.frames.count ?? 0
            let frames = count == 1 ? "1 frame" : "\(count) frames"
            let stock = (roll?.roll_info?.metadata.film_stock ?? "")
                .trimmingCharacters(in: .whitespaces)
            return stock.isEmpty ? frames : "\(stock) · \(frames)"
        }
        var parts: [String] = []
        if let roll, roll.frames.count > 1, let idx = activeIndex {
            parts.append(String(format: "%02d / %d", idx + 1, roll.frames.count))
        }
        if let rollName { parts.append(rollName) }
        return parts.joined(separator: " · ")
    }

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
        let key = Self.normalizeSection(section)
        return editor?.sections.first { $0.section == key }?.modified ?? false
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

    /// The stroke being painted (mirrors `burnState.pendingStroke`).
    var burnPendingStroke: WireBurnStroke? {
        get { burnState.pendingStroke }
        set {
            burnState.pendingStroke = newValue
            refreshPreviewIfNeeded(force: true)
        }
    }

    // MARK: Session loop

    /// Advance background work, drain events, refresh snapshots + preview.
    func tick() {
        bridge.tick(visible: visibleFrameIndices(), negativesShown: editor == nil && showNegatives)
        settleAfterDispatch()
    }

    /// Re-read snapshots and preview without ticking the session.
    func refresh() {
        settleAfterDispatch()
    }

    func refreshPreview() {
        refreshPreviewIfNeeded(force: true)
    }

    func settleAfterDispatch() {
        processEvents(bridge.takeEvents())
        refreshSnapshots()
        refreshPreviewIfNeeded(force: false)
        requestProjectCoversIfNeeded()
    }

    /// Slider ticks update the preview before refreshing snapshots, so the
    /// editor snapshot is decoded once (with the new preview epoch) instead
    /// of once before and once after `updatePreview`.
    func settlePreviewEdit() {
        processEvents(bridge.takeEvents())
        refreshPreviewIfNeeded(force: true)
        refreshSnapshots()
        requestProjectCoversIfNeeded()
    }

    func visibleFrameIndices() -> [Int] {
        if let editor { return [editor.index] }
        if let shown = roll?.shown, !shown.isEmpty { return shown }
        return Array(roll?.frames.indices ?? 0..<0)
    }

    func send(_ action: [String: Any]) {
        guard bridge.dispatch(action) else { return }
        settleAfterDispatch()
    }

    func send(_ kind: String, _ extra: [String: Any] = [:]) {
        var action = extra
        action["kind"] = kind
        send(action)
    }

    func settingsDict(_ value: WireSettings) -> [String: Any] {
        bridge.jsonObject(value) ?? [:]
    }

    /// Record the open frame's settings for a later "copy from last".
    func noteEdited() {
        guard let frame = editor?.frame else { return }
        if let lastPath = lastEditedPath, lastPath != frame.path, let last = lastEditedSettings {
            previousEditSettings = last
        }
        lastEditedPath = frame.path
        lastEditedSettings = frame.settings
    }

    static func normalizeSection(_ section: String) -> String {
        switch section.lowercased().replacingOccurrences(of: " ", with: "") {
        case "basic": "basic"
        case "tone": "tone"
        case "whitebalance": "white_balance"
        case "printcharacter", "finishing": "print_character"
        case "colour", "color": "colour"
        default: section
        }
    }

    static func normalizeFlag(_ flag: String) -> String {
        switch flag.lowercased() {
        case "pick": "Pick"
        case "reject", "rejected": "Reject"
        default: "None"
        }
    }

    func processEvents(_ events: [WireSessionEvent]) {
        for event in events {
            switch event.kind {
            case "thumb_rendered", "roll_cover_rendered":
                insertThumbnails([event.image_id].compactMap({ $0 }) + (event.image_ids ?? []))
            case "editor_opened", "editor_image_loaded", "editor_committed", "invalidate_editor":
                break // snapshot + preview refresh below covers these
            case "editor_closed":
                if event.reset == true {
                    if !thumbImages.isEmpty { thumbImages.removeAll() }
                    if cpuPreviewImageId != nil { cpuPreviewImageId = nil }
                }
            case "clear_all_frame_textures":
                if !thumbImages.isEmpty { thumbImages.removeAll() }
                if cpuPreviewImageId != nil { cpuPreviewImageId = nil }
            case "clear_all_roll_covers":
                break // pruned by loadThumbnailImages against live ids
            case "share_exported":
                handleShareExported(event)
            default:
                break
            }
        }
    }

    /// Insert thumbnails for ids views actually need. Background render
    /// events pass `requestedOnly: true` so off-screen frames are not copied
    /// into AppKit images on the main thread.
    func insertThumbnails(_ ids: [UInt64], requestedOnly: Bool = true) {
        var additions: [UInt64: NSImage] = [:]
        for id in ids where (!requestedOnly || requestedThumbnailIds.contains(id))
            && thumbImages[id] == nil && additions[id] == nil
        {
            if let image = bridge.getImageRgbCGImage(id: id) {
                additions[id] = image
            }
        }
        guard !additions.isEmpty else { return }
        var updated = thumbImages
        for (id, image) in additions { updated[id] = image }
        thumbImages = updated
    }

    func requestThumbnail(_ id: UInt64) {
        requestedThumbnailIds.insert(id)
        ensureThumbnail(id)
    }

    func ensureThumbnail(_ id: UInt64) {
        insertThumbnails([id], requestedOnly: false)
    }

    func flushAndClose() {
        guard !didFlushOnClose else { return }
        didFlushOnClose = true
        bridge.flushOnClose()
    }
}

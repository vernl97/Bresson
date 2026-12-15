import AppKit
import Foundation
import Observation
import SwiftUI

/// Observable box for one thumbnail so views observe only the image they
/// display instead of the whole thumbnail dictionary.
@Observable
final class ThumbnailBox {
    var image: NSImage? = nil
}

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

    // Derived snapshot state (refreshed by `refreshDerivedState()` in
    // EditorStoreSnapshots.swift). Stored so reassigning unrelated parts of
    // `editor`/`roll` does not invalidate every observer; values are only
    // written when they actually change.
    var hasOpenFrame = false
    var hasOpenRoll = false
    var hasRollFrames = false
    var isConverted = false
    var analysisStale = false
    var modifiedSections: Set<String> = []
    var canPastePrev = false
    var canReset = false
    var isLoading = false
    var loadError: String? = nil
    var frameTitle: String = "No image"
    var frameSubtitle: String = ""
    var convertDialogOpen = false
    var exportDialogOpen = false
    var exposurePrompt: WireExposurePrompt? = nil
    var fullSize: [Int]? = nil

    /// Uncommitted burn stroke being painted (kept out of `BurnToolState`
    /// so brush slider changes don't copy/invalidate a long stroke).
    var pendingBurnStroke: WireBurnStroke? = nil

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
    @ObservationIgnored var cursorUV: CGPoint? = nil

    var metalNeg: MetalNegInput?
    var metalView: MetalViewInput?
    var metalLocal: MetalLocalInput?
    var metalBeforeView: MetalViewInput?
    var metalBeforeLocal: MetalLocalInput?
    var metalOverlay: MetalRgbaOverlayInput?
    /// CPU fallback when no GPU buffers are installed (parity renders).
    var cpuPreviewImage: NSImage?

    @ObservationIgnored private var thumbnailBoxes: [UInt64: ThumbnailBox] = [:]
    /// Compatibility view for tests/previews: only ids whose image has loaded.
    var thumbImages: [UInt64: NSImage] {
        get { thumbnailBoxes.compactMapValues(\.image) }
        set {
            for id in Array(thumbnailBoxes.keys) where newValue[id] == nil {
                thumbnailBoxes[id]?.image = nil
                thumbnailBoxes.removeValue(forKey: id)
            }
            for (id, image) in newValue {
                let box = thumbnailBoxes[id] ?? ThumbnailBox()
                if thumbnailBoxes[id] == nil { thumbnailBoxes[id] = box }
                if box.image !== image { box.image = image }
            }
            lastThumbnailLiveIds = nil
        }
    }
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
    /// Pixel-quantized cursor bucket of the last readout FFI call.
    @ObservationIgnored var lastReadoutKey: Int? = nil
    @ObservationIgnored var lastReadoutStamp: SessionSnapshotStamp? = nil
    @ObservationIgnored var lastThumbnailLiveIds: Set<UInt64>? = nil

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

    /// Preview-only store backed by an inert bridge (no Rust session, no
    /// ticking). Mock state is injected by `PreviewFixtures`.
    init(preview: Bool) {
        _ = preview
        bridge = NlpBridge(previewOnly: true)
        presets = WirePresetsCatalog()
    }

    // MARK: Convenience computed properties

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

    func sendAction<T: Encodable>(_ action: T) {
        guard bridge.dispatch(action) else { return }
        settleAfterDispatch()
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
                    clearThumbnails()
                    if cpuPreviewImageId != nil { cpuPreviewImageId = nil }
                }
            case "clear_all_frame_textures":
                clearThumbnails()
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

    /// Thumbnail image for `id`. Reading this observes only that id's box,
    /// so other thumbnails loading/clearing cannot invalidate the view.
    func thumbnailImage(_ id: UInt64) -> NSImage? {
        thumbnailBoxes[id]?.image
    }

    /// Clear every loaded thumbnail (firing each visible tile) and drop the
    /// boxes; `loadThumbnailImages()` recreates nil boxes for live ids.
    func clearThumbnails() {
        for box in thumbnailBoxes.values { box.image = nil }
        thumbnailBoxes.removeAll()
        lastThumbnailLiveIds = nil
    }

    /// Keep one box per live thumbnail id (nil boxes included) and drop
    /// boxes for ids the snapshots no longer reference.
    func syncThumbnailBoxes(live: Set<UInt64>) {
        let stale = thumbnailBoxes.keys.filter { !live.contains($0) }
        for id in stale {
            thumbnailBoxes[id]?.image = nil
            thumbnailBoxes.removeValue(forKey: id)
        }
        for id in live where thumbnailBoxes[id] == nil {
            thumbnailBoxes[id] = ThumbnailBox()
        }
    }

    /// Insert thumbnails for ids views actually need. Background render
    /// events pass `requestedOnly: true` so off-screen frames are not copied
    /// into AppKit images on the main thread.
    func insertThumbnails(_ ids: [UInt64], requestedOnly: Bool = true) {
        var seen: Set<UInt64> = []
        for id in ids {
            guard (!requestedOnly || requestedThumbnailIds.contains(id)),
                  !seen.contains(id),
                  thumbnailBoxes[id]?.image == nil else { continue }
            seen.insert(id)
            guard let image = bridge.getImageRgbCGImage(id: id) else { continue }
            let box = thumbnailBoxes[id] ?? ThumbnailBox()
            if thumbnailBoxes[id] == nil { thumbnailBoxes[id] = box }
            box.image = image
        }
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

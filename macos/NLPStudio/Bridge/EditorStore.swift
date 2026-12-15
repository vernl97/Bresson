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
    var filmDialogPending = false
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
    var thumbSize: Double = 180 // clamped minThumbSize...maxThumbSize by setThumbSize
    var rollGridWidth: CGFloat = 1400
    private var rollUsableWidth: Double {
        Double(rollGridWidth) - Double(RollGridMetrics.gridPadding) * 2
            + Double(RollGridMetrics.tileSpacing)
    }
    /// Thumbnail size that yields exactly `cols` frames per row at the
    /// current grid width (0.5pt under the exact threshold so floored
    /// column math can't land a row short).
    func thumbSize(forColumns cols: Int) -> Double {
        rollUsableWidth / Double(cols) - Double(RollGridMetrics.tileSpacing) - 0.5
    }
    /// Biggest thumbnail size that still fits `RollGridMetrics.maxZoomColumns`
    /// per row in the current grid width.
    var maxThumbSize: Double {
        max(110, thumbSize(forColumns: RollGridMetrics.maxZoomColumns))
    }
    /// Smallest thumbnail size that keeps at most
    /// `RollGridMetrics.maxColumnsPerRow` frames per row in the current
    /// grid width, so widening the window can't densify the grid past it.
    var minThumbSize: Double {
        max(110, thumbSize(forColumns: RollGridMetrics.maxColumnsPerRow))
    }
    /// Densest row allowed at this width (the 110pt floor may cap below 9).
    var maxRollColumnCount: Int {
        max(1, Int(floor(rollUsableWidth
            / (minThumbSize + Double(RollGridMetrics.tileSpacing)))))
    }
    /// Sparsest row allowed: 3 per row, unless the width fits fewer.
    var minRollColumnCount: Int {
        min(RollGridMetrics.maxZoomColumns, maxRollColumnCount)
    }
    /// Frames per row at the current thumb size and grid width.
    var rollColumnCount: Int {
        let cols = Int(floor(rollUsableWidth
            / (thumbSize + Double(RollGridMetrics.tileSpacing))))
        return min(max(cols, minRollColumnCount), maxRollColumnCount)
    }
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

    @ObservationIgnored var thumbnailBoxes: [UInt64: ThumbnailBox] = [:]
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
    /// Dismissed session toasts, hidden until they leave the wire snapshot.
    @ObservationIgnored var dismissedToastKeys: Set<String> = []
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
        switch section.lowercased().replacing(" ", with: "") {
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

    func flushAndClose() {
        guard !didFlushOnClose else { return }
        didFlushOnClose = true
        bridge.flushOnClose()
    }
}

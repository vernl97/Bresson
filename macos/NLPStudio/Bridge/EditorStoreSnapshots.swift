import AppKit
import Foundation

extension EditorStore {
    /// Pull the latest roll/editor snapshots into the observable mirror.
    /// `settings` resyncs from the open frame (the session applies WB
    /// corrections server-side, so its copy is authoritative); the
    /// pending crop/heal/burn tool states survive resyncs.
    func refreshSnapshots() {
        let previousIndex = editor?.index
        let previousFrame = editor?.frame
        var rollChanged = false
        var editorChanged = false
        let rollRevision = bridge.sessionRevision()
        let deferRollDuringDrag = isDraggingEdit && roll?.view == "editor"
        if roll == nil || rollRevision == nil || (rollRevision != lastRollSnapshotRevision && !deferRollDuringDrag) {
            if let snap = bridge.rollSnapshot() {
                if snap != roll {
                    roll = snap
                    rollChanged = true
                }
                lastRollSnapshotRevision = rollRevision ?? snap.revision
            }
        }
        let editorStamp = bridge.snapshotStamp()
        if roll?.view == "editor" {
            let canReuseEditor = editor != nil && editorStamp != nil
                && editorStamp == lastEditorSnapshotStamp
            if !canReuseEditor {
                let snap = bridge.editorSnapshot()
                if snap != editor {
                    editor = snap
                    editorChanged = true
                }
                if let snap {
                    lastEditorSnapshotStamp = editorStamp
                        ?? SessionSnapshotStamp(revision: snap.revision, previewEpoch: 0)
                    if snap.index != previousIndex {
                        handleFrameChange(from: previousFrame, to: snap)
                    }
                    if settings != snap.frame.settings { settings = snap.frame.settings }
                } else {
                    lastEditorSnapshotStamp = nil
                }
            }
        } else {
            if editor != nil {
                editor = nil
                editorChanged = true
            }
            lastEditorSnapshotStamp = nil
        }
        if rollChanged || editorChanged { refreshDerivedState() }
        syncToastsFromRoll()
        loadThumbnailImages()
        clampHealSelection()
    }

    /// Recompute stored derived snapshot state. Only assigns properties whose
    /// value actually changed so equal snapshot refreshes do not invalidate
    /// observers.
    func refreshDerivedState() {
        let currentRoll = roll
        let currentEditor = editor
        let newHasRollFrames = !(currentRoll?.frames.isEmpty ?? true)
        let newHasOpenRoll = currentRoll?.folder != nil || newHasRollFrames
        let newHasOpenFrame = currentEditor != nil
        let newIsConverted = currentEditor?.frame.converted ?? false
        let newAnalysisStale = currentEditor?.analysis_stale ?? false
        var newModifiedSections = Set<String>()
        if let sections = currentEditor?.sections {
            for section in sections where section.modified {
                newModifiedSections.insert(Self.normalizeSection(section.section))
            }
        }
        let newCanPastePrev = currentEditor?.can_paste_prev ?? false
        let newCanReset = currentEditor?.can_reset ?? false
        let newIsLoading = currentEditor?.editor_loading ?? false
        let newLoadError = currentEditor?.editor_error
        let newConvertDialogOpen = currentRoll?.convert_dialog != nil
        let newExportDialogOpen = currentRoll?.export_targets != nil
        let newFilmDialogPending = currentRoll?.film_dialog_pending ?? false
        let newExposurePrompt = currentRoll?.exposure_prompt
        let newFullSize = currentEditor?.full_size

        let newFrameTitle: String
        if let currentEditor {
            newFrameTitle = currentEditor.frame.name
        } else if newHasOpenRoll {
            newFrameTitle = currentRoll?.roll_name ?? "Roll"
        } else if let currentRoll, let idx = currentRoll.active,
                  currentRoll.frames.indices.contains(idx) {
            newFrameTitle = currentRoll.frames[idx].name
        } else {
            newFrameTitle = "No image"
        }

        let newFrameSubtitle: String
        if currentEditor == nil, newHasOpenRoll {
            let count = currentRoll?.frames.count ?? 0
            let frames = count == 1 ? "1 frame" : "\(count) frames"
            let stock = (currentRoll?.roll_info?.metadata.film_stock ?? "")
                .trimmingCharacters(in: .whitespaces)
            newFrameSubtitle = stock.isEmpty ? frames : "\(stock) · \(frames)"
        } else {
            var parts: [String] = []
            if let currentRoll, currentRoll.frames.count > 1,
               let idx = currentEditor?.index ?? currentRoll.active {
                let position = (idx + 1).formatted(.number.precision(.integerLength(2...)))
                let total = currentRoll.frames.count.formatted()
                parts.append("\(position) / \(total)")
            }
            if let rollName = currentRoll?.roll_name { parts.append(rollName) }
            newFrameSubtitle = parts.joined(separator: " · ")
        }

        if hasRollFrames != newHasRollFrames { hasRollFrames = newHasRollFrames }
        if hasOpenRoll != newHasOpenRoll { hasOpenRoll = newHasOpenRoll }
        if hasOpenFrame != newHasOpenFrame { hasOpenFrame = newHasOpenFrame }
        if isConverted != newIsConverted { isConverted = newIsConverted }
        if analysisStale != newAnalysisStale { analysisStale = newAnalysisStale }
        if modifiedSections != newModifiedSections { modifiedSections = newModifiedSections }
        if canPastePrev != newCanPastePrev { canPastePrev = newCanPastePrev }
        if canReset != newCanReset { canReset = newCanReset }
        if isLoading != newIsLoading { isLoading = newIsLoading }
        if loadError != newLoadError { loadError = newLoadError }
        if convertDialogOpen != newConvertDialogOpen { convertDialogOpen = newConvertDialogOpen }
        if exportDialogOpen != newExportDialogOpen { exportDialogOpen = newExportDialogOpen }
        if filmDialogPending != newFilmDialogPending { filmDialogPending = newFilmDialogPending }
        if exposurePrompt != newExposurePrompt { exposurePrompt = newExposurePrompt }
        if fullSize != newFullSize { fullSize = newFullSize }
        if frameTitle != newFrameTitle { frameTitle = newFrameTitle }
        if frameSubtitle != newFrameSubtitle { frameSubtitle = newFrameSubtitle }
    }

    func handleFrameChange(from previous: WireFrameSummary?, to snap: WireEditorSnapshot) {
        cancelDirtyPreviewRetry()
        if let previous, lastEditedPath == previous.path, let last = lastEditedSettings {
            previousEditSettings = last
        }
        let grid = cropState.gridMode
        cropState = cropStateFromSettings(snap.frame.settings)
        cropState.gridMode = grid
        healState.selectedIndex = nil
        pendingBurnStroke = nil
        pickingFilmBase = false
        readoutText = nil
        lastReadoutKey = nil
        lastReadoutStamp = nil
        if activeTool == .crop || activeTool == .whiteBalance {
            activeTool = .adjust
        }
        zoom = 1
        panOffset = .zero
    }

    func cropStateFromSettings(_ s: WireSettings) -> CropToolState {
        var state = CropToolState()
        state.insets = s.crop.count == 4 ? s.crop : [0, 0, 0, 0]
        state.angle = s.straighten
        state.aspect = s.crop_aspect
        state.lockedAspect = s.crop_aspect == "Free" ? "Original" : s.crop_aspect
        state.rotation = s.rotation
        state.flipH = s.flip_h
        return state
    }

    func clampHealSelection() {
        if let sel = healState.selectedIndex, !settings.heal.indices.contains(sel) {
            healState.selectedIndex = nil
        }
    }

    /// Session toasts → `ToastItem`s, keeping UUIDs stable across refreshes
    /// so the overlay animation does not churn.
    func syncToastsFromRoll() {
        let all = roll?.toasts ?? []
        if all == lastToastSignature { return }
        lastToastSignature = all
        let liveKeys = Set(all.map(\.toastKey))
        dismissedToastKeys.formIntersection(liveKeys)
        let wire = all.filter { !dismissedToastKeys.contains($0.toastKey) }
        var pool = toastItems
        var items: [ToastItem] = []
        items.reserveCapacity(wire.count)
        for toast in wire {
            if let idx = pool.firstIndex(where: { $0.wireKey == toast.toastKey }) {
                items.append(pool.remove(at: idx))
            } else {
                items.append(ToastItem(
                    kind: toast.error ? .error : .info,
                    title: toast.text,
                    showsRevealInFinder: toast.reveal != nil,
                    expiresAt: toast.expiresAt,
                    wireKey: toast.toastKey
                ))
            }
        }
        toastItems = items
    }

    /// Hide a toast and remember the dismissal until the session drops it.
    func dismissToast(_ item: ToastItem) {
        if let key = item.wireKey {
            dismissedToastKeys.insert(key)
        }
        toastItems.removeAll { $0.id == item.id }
    }

    func loadThumbnailImages() {
        var live: Set<UInt64> = []
        for frame in roll?.frames ?? [] {
            if let id = frame.thumb_id { live.insert(id) }
            if let id = frame.thumb_neg_id { live.insert(id) }
        }
        if let editor {
            if let id = editor.frame.thumb_id { live.insert(id) }
            if let id = editor.frame.thumb_neg_id { live.insert(id) }
        }
        for project in roll?.projects ?? [] {
            live.formUnion(project.cover_ids)
        }
        // Covers render into thumbnail boxes too; keep everything the roll
        // snapshot still references and drop the rest. Thumbnails are
        // converted lazily by the views that need them (`requestThumbnail`),
        // never eagerly for every frame in the roll. Create nil boxes for
        // every live id before views read them so observation can track the
        // individual box's `image`.
        if live == lastThumbnailLiveIds { return }
        lastThumbnailLiveIds = live
        requestedThumbnailIds.formIntersection(live)
        syncThumbnailBoxes(live: live)
    }
}

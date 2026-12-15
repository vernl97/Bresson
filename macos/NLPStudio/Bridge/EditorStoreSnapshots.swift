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
        let wire = roll?.toasts ?? []
        if wire == lastToastSignature { return }
        lastToastSignature = wire
        var pool = toastItems
        var items: [ToastItem] = []
        items.reserveCapacity(wire.count)
        for toast in wire {
            if let idx = pool.firstIndex(where: { $0.title == toast.text && $0.isError == toast.error }) {
                items.append(pool.remove(at: idx))
            } else {
                items.append(ToastItem(
                    kind: toast.error ? .error : .info,
                    title: toast.text,
                    showsRevealInFinder: toast.reveal != nil
                ))
            }
        }
        toastItems = items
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

    // MARK: Preview

    /// Settings the Metal preview renders with, mirroring egui's
    /// `preview_settings`: while cropping the uncropped frame with the
    /// pending straighten/turns; a pending burn stroke rides along.
    /// `nil` means "the session's own settings".
    func previewOverrideSettings() -> WireSettings? {
        var s = settings
        var changed = false
        if activeTool == .crop {
            s.crop = [0, 0, 0, 0]
            // Live straighten is rendered on GPU while cropping; applying the crop commits cropState.angle to Rust.
            s.straighten = 0
            s.rotation = cropState.rotation
            s.flip_h = cropState.flipH
            changed = true
        }
        if let stroke = pendingBurnStroke {
            s.burn.append(stroke)
            changed = true
        }
        guard changed else { return nil }
        if let frame = editor?.frame, s == frame.settings { return nil }
        return s
    }

    func refreshPreviewIfNeeded(force: Bool) {
        cancelDirtyPreviewRetry()
        guard let ed = editor else {
            if metalNeg != nil { metalNeg = nil }
            if metalView != nil { metalView = nil }
            if metalLocal != nil { metalLocal = nil }
            if metalBeforeView != nil { metalBeforeView = nil }
            if metalBeforeLocal != nil { metalBeforeLocal = nil }
            if metalOverlay != nil { metalOverlay = nil }
            if cpuPreviewImage != nil { cpuPreviewImage = nil }
            if cpuPreviewImageId != nil { cpuPreviewImageId = nil }
            return
        }
        guard let reply = bridge.updatePreview(
            index: ed.index,
            dragging: isDraggingEdit,
            cropping: activeTool == .crop,
            before: showBefore,
            split: showSplit,
            clipShadows: showShadowClipping,
            clipHighlights: showHighlightClipping,
            gpu: true,
            overrideSettings: previewOverrideSettings()
        ) else { return }

        if reply.gpu_neg_id != nil {
            cpuPreviewImage = nil
            cpuPreviewImageId = nil
            if metalNeg?.id != reply.gpu_neg_id {
                metalNeg = bridge.getGpuNeg()
            }
            if metalView?.id != reply.gpu_view_id {
                metalView = bridge.getGpuView(before: false)
            }
            if let localId = reply.gpu_local_id {
                if metalLocal?.id != localId {
                    metalLocal = bridge.getGpuLocal(before: false)
                }
            } else if metalLocal != nil {
                metalLocal = nil
            }
            if (showSplit || showBefore), reply.gpu_before_id != nil {
                if metalBeforeView?.id != reply.gpu_before_id {
                    metalBeforeView = bridge.getGpuView(before: true)
                    metalBeforeLocal = bridge.getGpuLocal(before: true)
                }
            } else {
                if metalBeforeView != nil { metalBeforeView = nil }
                if metalBeforeLocal != nil { metalBeforeLocal = nil }
            }
        } else if let cpuId = reply.cpu_preview_id, cpuPreviewImageId != cpuId {
            cpuPreviewImageId = cpuId
            cpuPreviewImage = bridge.getImageRgbCGImage(id: cpuId)
        }

        if showClipping, let clipId = reply.clip_id {
            if metalOverlay?.id != clipId {
                metalOverlay = bridge.getImageRgba(id: clipId)
            }
        } else if activeTool == .burn, burnState.showOverlay {
            let overlayId = bridge.burnOverlayId()
            if metalOverlay == nil || overlayId == 0 || metalOverlay?.id != overlayId {
                metalOverlay = bridge.burnOverlayImage()
            }
        } else if activeTool == .heal, healState.visualizeSpots {
            let overlayId = bridge.visualizeSpotsId(level: healState.visualizeLevel)
            if metalOverlay == nil || overlayId == 0 || metalOverlay?.id != overlayId {
                metalOverlay = bridge.visualizeSpotsImage(level: healState.visualizeLevel)
            }
        } else if metalOverlay != nil {
            metalOverlay = nil
        }

        // Pull the updated histogram, curves, and preview size produced by
        // updatePreview, but only when the preview epoch or session revision
        // actually changed since the last decoded snapshot.
        let stamp = bridge.snapshotStamp()
        if editor == nil || stamp == nil || stamp != lastEditorSnapshotStamp {
            if let updated = bridge.editorSnapshot() {
                if updated != editor {
                    editor = updated
                    refreshDerivedState()
                }
                lastEditorSnapshotStamp = stamp
                    ?? SessionSnapshotStamp(revision: updated.revision, previewEpoch: 0)
            }
        }
        if reply.dirty {
            scheduleDirtyPreviewRetry()
        }
    }

    func cancelDirtyPreviewRetry() {
        dirtyPreviewRetryTask?.cancel()
        dirtyPreviewRetryTask = nil
    }

    func scheduleDirtyPreviewRetry() {
        dirtyPreviewRetryTask?.cancel()
        dirtyPreviewRetryTask = Task { @MainActor [weak self] in
            do {
                try await Task.sleep(for: .milliseconds(30))
            } catch {
                return
            }
            guard let self, !Task.isCancelled else { return }
            self.dirtyPreviewRetryTask = nil
            self.refreshPreviewIfNeeded(force: false)
        }
    }
}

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
        let rollRevision = bridge.sessionRevision()
        let deferRollDuringDrag = isDraggingEdit && roll?.view == "editor"
        if roll == nil || rollRevision == nil || (rollRevision != lastRollSnapshotRevision && !deferRollDuringDrag) {
            if let snap = bridge.rollSnapshot() {
                if snap != roll { roll = snap }
                lastRollSnapshotRevision = rollRevision ?? snap.revision
            }
        }
        let editorStamp = bridge.snapshotStamp()
        if roll?.view == "editor" {
            let canReuseEditor = editor != nil && editorStamp != nil
                && editorStamp == lastEditorSnapshotStamp
            if !canReuseEditor {
                let snap = bridge.editorSnapshot()
                if snap != editor { editor = snap }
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
            if editor != nil { editor = nil }
            lastEditorSnapshotStamp = nil
        }
        syncToastsFromRoll()
        loadThumbnailImages()
        clampHealSelection()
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
        burnState.pendingStroke = nil
        pickingFilmBase = false
        readoutText = nil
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
        // Covers render into thumbImages too; keep everything the roll
        // snapshot still references and drop the rest. Thumbnails are
        // converted lazily by the views that need them (`requestThumbnail`),
        // never eagerly for every frame in the roll. Only touch the
        // observable dictionary when the live set actually changed.
        let stale = thumbImages.keys.filter { !live.contains($0) }
        requestedThumbnailIds.formIntersection(live)
        guard !stale.isEmpty else { return }
        var updated = thumbImages
        for id in stale { updated.removeValue(forKey: id) }
        thumbImages = updated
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
        if let stroke = burnState.pendingStroke {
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
                if updated != editor { editor = updated }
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

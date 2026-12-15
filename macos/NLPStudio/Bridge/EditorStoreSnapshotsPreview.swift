import AppKit
import Foundation

extension EditorStore {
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

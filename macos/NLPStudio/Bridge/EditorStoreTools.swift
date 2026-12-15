import Foundation
import SwiftUI

extension EditorStore {
    // MARK: Tool selection / eyedroppers

    func selectTool(_ tool: EditorTool) {
        // Captured before a pending crop commits itself into `.adjust`, so
        // pressing Adjust while cropping only switches tools instead of
        // being read as a second Adjust press (which toggles the panel).
        let wasAdjust = activeTool == .adjust
        if activeTool == .crop, tool != .crop {
            applyCrop()
        }
        if tool == .crop {
            EditorMotion.withAnimation(EditorAnimation.panelSpring) { showInspector = true }
            enterCrop()
            return
        }
        // The Adjust button doubles as the Color Adjustments panel toggle:
        // pressing it while that panel is already open hides the sidebar
        // with a slide, rather than snapping it away.
        if tool == .adjust, wasAdjust, showInspector {
            EditorMotion.withAnimation(EditorAnimation.panelSpring) { showInspector = false }
            return
        }
        activeTool = tool
        // Every tool's control card lives in the right inspector, so picking
        // one brings the sidebar back if it was hidden.
        EditorMotion.withAnimation(EditorAnimation.panelSpring) { showInspector = true }
        if tool != .whiteBalance {
            pickingFilmBase = false
        }
        if tool == .heal || tool == .burn {
            showBefore = false
            showSplit = false
            refreshPreviewIfNeeded(force: true)
        }
    }

    func startPickFilmBase() {
        pickingFilmBase = true
        activeTool = .whiteBalance
        showInspector = true
    }

    func handleEyedropperClick(u: Float, v: Float) {
        guard let idx = activeIndex else { return }
        let ok: Bool
        if pickingFilmBase {
            ok = bridge.pickFilmBase(index: idx, u: u, v: v)
            if ok {
                pickingFilmBase = false
                activeTool = .adjust
            }
        } else {
            ok = bridge.pickWb(index: idx, u: u, v: v)
        }
        settleAfterDispatch()
        if ok { noteEdited() }
    }

    func cancelActiveTool() {
        if pickingFilmBase {
            pickingFilmBase = false
            activeTool = .adjust
            return
        }
        if activeTool == .crop {
            cancelCrop()
            return
        }
        if activeTool == .burn {
            pendingBurnStroke = nil
        }
        activeTool = .adjust
        clearReadout()
        refreshPreviewIfNeeded(force: true)
    }

    // MARK: Crop

    func enterCrop() {
        let entering = activeTool != .crop
        if entering {
            activeTool = .crop
            // Pressing Crop snaps the photo to the middle at 100% (fit):
            // zoom 1 pins it dead-centre and drops any pan. The canvas
            // deliberately does not anchor across entering crop (see
            // `anchorAcrossCropSwitch`), or it would undo this.
            zoom = 1
            panOffset = .zero
        }
        pickingFilmBase = false
        let grid = cropState.gridMode
        cropState = cropStateFromSettings(settings)
        cropState.gridMode = grid
        refreshPreviewIfNeeded(force: true)
    }

    func applyCrop() {
        guard activeIndex != nil else { return }
        let pending = cropState
        activeTool = .adjust
        commitSettings {
            $0.crop = pending.insets
            $0.straighten = pending.angle
            $0.crop_aspect = pending.aspect
            $0.rotation = pending.rotation
            $0.flip_h = pending.flipH
        }
    }

    func cancelCrop() {
        let grid = cropState.gridMode
        cropState = cropStateFromSettings(settings)
        cropState.gridMode = grid
        activeTool = .adjust
        refreshPreviewIfNeeded(force: true)
    }

    func resetCrop() {
        cropState.insets = [0, 0, 0, 0]
        cropState.angle = 0
        cropState.aspect = "Original"
        cropState.lockedAspect = "Original"
        cropState.swapped = false
        cropState.rotation = 0
        cropState.flipH = false
        cropState.levelArmed = false
        cropFitAspect()
        refreshPreviewIfNeeded(force: true)
    }

    func detectCrop() {
        guard let idx = activeIndex,
              let found = bridge.detectCrop(index: idx) else { return }
        cropState.insets = found.crop
        cropState.angle = found.straighten
        cropState.aspect = "Free"
        cropState.swapped = false
        refreshPreviewIfNeeded(force: true)
    }

    /// Straighten against the detected horizon only, keeping the pending
    /// crop rectangle (the reference's Auto Straighten).
    func autoStraightenCrop() {
        guard let idx = activeIndex,
              let found = bridge.detectCrop(index: idx) else { return }
        cropState.angle = found.straighten
        refreshPreviewIfNeeded(force: true)
    }

    /// `clockwise == nil` flips horizontally (Rust `CropEdit::transform`).
    func cropTransform(clockwise: Bool?) {
        switch clockwise {
        case .some(true):
            cropState.rotation = (cropState.rotation + 1) % 4
            cropState.insets = Self.rotateInsets(cropState.insets, clockwise: true)
        case .some(false):
            cropState.rotation = (cropState.rotation + 3) % 4
            cropState.insets = Self.rotateInsets(cropState.insets, clockwise: false)
        case nil:
            cropState.flipH.toggle()
            if cropState.insets.count == 4 {
                cropState.insets = [
                    cropState.insets[2], cropState.insets[1],
                    cropState.insets[0], cropState.insets[3],
                ]
            }
        }
        cropFitAspect()
        refreshPreviewIfNeeded(force: true)
    }

    func rotateCrop(clockwise: Bool) {
        cropTransform(clockwise: clockwise)
    }

    func flipCropHorizontal() {
        cropTransform(clockwise: nil)
    }

    static func rotateInsets(_ c: [Float], clockwise: Bool) -> [Float] {
        guard c.count == 4 else { return c }
        return clockwise ? [c[3], c[0], c[1], c[2]] : [c[1], c[2], c[3], c[0]]
    }

    func cropFitAspect() {
        guard let fitted = bridge.cropFitAspect(
            insets: cropState.insets,
            rotation: cropState.rotation,
            aspect: cropState.aspect,
            swapped: cropState.swapped
        ) else { return }
        cropState.insets = fitted
        refreshPreviewIfNeeded(force: false)
    }

    /// Alias used by CropToolCardView.
    func fitCropAspect() {
        cropFitAspect()
    }

    func toggleCropAspectLock() {
        if cropState.aspect != "Free" {
            cropState.lockedAspect = cropState.aspect
            cropState.aspect = "Free"
        } else {
            cropState.aspect = cropState.lockedAspect
        }
        cropState.swapped = false
        cropFitAspect()
        refreshPreviewIfNeeded(force: true)
    }
}

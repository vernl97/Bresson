import Foundation
import SwiftUI

extension EditorStore {

    // MARK: Heal

    func healPlaceSpot(points: [[Float]], rect: CGRect) {
        guard let idx = activeIndex, !points.isEmpty else { return }
        let placed = bridge.healPlaceSpot(
            index: idx,
            points: points,
            rect: [Float(rect.minX), Float(rect.minY), Float(rect.width), Float(rect.height)],
            radius: healState.radius,
            opacity: healState.opacity,
            mode: healState.mode
        )
        if let placed {
            healState.selectedIndex = placed.selected
        }
        settleAfterDispatch()
        if placed != nil { noteEdited() }
    }

    /// Canvas-facing overload (points already in normalised source UV).
    func healPlaceSpot(points: [CGPoint], rect: CGRect) {
        healPlaceSpot(points: points.map { [Float($0.x), Float($0.y)] }, rect: rect)
    }

    func healSelectSpot(at index: Int) {
        guard settings.heal.indices.contains(index) else { return }
        healState.selectedIndex = index
        let spot = settings.heal[index]
        healState.radius = spot.radius
        healState.opacity = spot.opacity
        healState.mode = spot.mode
    }

    func updateHealSpot(_ spot: WireHealSpot, at index: Int) {
        guard settings.heal.indices.contains(index) else { return }
        commitSettings { $0.heal[index] = spot }
    }

    func healDeleteSelected() {
        guard let sel = healState.selectedIndex, settings.heal.indices.contains(sel) else { return }
        commitSettings { $0.heal.remove(at: sel) }
        healState.selectedIndex = nil
    }

    func healResetAll() {
        guard !settings.heal.isEmpty else { return }
        commitSettings { $0.heal.removeAll() }
        healState.selectedIndex = nil
    }

    func healStepSize(larger: Bool) {
        let factor: Float = larger ? HealToolState.sizeStep : 1 / HealToolState.sizeStep
        healState.radius = min(max(healState.radius * factor, HealToolState.minRadius), HealToolState.maxRadius)
        if let sel = healState.selectedIndex, settings.heal.indices.contains(sel) {
            let radius = healState.radius
            commitSettings { $0.heal[sel].radius = radius }
        }
    }

    // MARK: Burn

    func burnUpdatePending(_ stroke: WireBurnStroke?) {
        if pendingBurnStroke == nil, stroke == nil { return }
        pendingBurnStroke = stroke
        refreshPreviewIfNeeded(force: true)
    }

    func burnCommitStroke(_ stroke: WireBurnStroke) {
        pendingBurnStroke = nil
        commitSettings { $0.burn.append(stroke) }
    }

    func burnResetAll() {
        if pendingBurnStroke != nil { pendingBurnStroke = nil }
        guard !settings.burn.isEmpty else { return }
        commitSettings { $0.burn.removeAll() }
    }

    func burnStepSize(larger: Bool) {
        let factor: Float = larger ? BurnToolState.sizeStep : 1 / BurnToolState.sizeStep
        burnState.radius = min(max(burnState.radius * factor, BurnToolState.minRadius), BurnToolState.maxRadius)
    }

    // MARK: Canvas mapping / readout / zoom

    func canvasToUV(point: CGPoint, imageRect: CGRect) -> [Float]? {
        guard let idx = activeIndex else { return nil }
        return bridge.canvasToUV(index: idx, rect: imageRect, point: point)
    }

    func canvasToScreen(uv: [Float], imageRect: CGRect) -> CGPoint? {
        guard let idx = activeIndex else { return nil }
        return bridge.canvasToScreen(index: idx, rect: imageRect, uv: uv)
    }

    /// Screen points for a brush radius expressed as a fraction of the
    /// source's long edge (Rust `CanvasMap::screen_radius`). The displayed
    /// rect is the cropped/turned output, so its long edge is not the
    /// source's whenever a crop or straighten is applied.
    func screenRadius(_ radius: Float, imageRect: CGRect) -> CGFloat {
        let fallback = CGFloat(radius) * max(imageRect.width, imageRect.height)
        guard let source = editor?.source_size, source.count == 2 else { return fallback }
        let outputWidth = editor?.preview_size?.first ?? metalNeg.map { Int($0.width) } ?? 0
        guard outputWidth > 0 else { return fallback }
        let sourceLong = CGFloat(max(source[0], source[1]))
        return CGFloat(radius) * sourceLong * imageRect.width / CGFloat(outputWidth)
    }

    /// Canvas-facing overload used by the heal overlay.
    func canvasToScreen(uv: CGPoint, imageRect: CGRect) -> CGPoint {
        canvasToScreen(uv: [Float(uv.x), Float(uv.y)], imageRect: imageRect) ?? uv
    }

    /// Quantize the cursor position to a preview pixel bucket so repeated
    /// moves within one pixel skip the readout FFI call.
    private func readoutKey(u: Float, v: Float) -> Int {
        let size = editor?.preview_size
        let width: Int
        let height: Int
        if let size, size.count >= 2, size[0] >= 2, size[1] >= 2 {
            width = size[0]
            height = size[1]
        } else {
            width = 1024
            height = 1024
        }
        let w = min(max(width, 2), 0x7FFF)
        let h = min(max(height, 2), 0x7FFF)
        let fx = min(max(u, 0), 1)
        let fy = min(max(v, 0), 1)
        let px = min(Int(fx * Float(w)), w - 1)
        let py = min(Int(fy * Float(h)), h - 1)
        return (w << 45) | (h << 30) | (px << 15) | py
    }

    func updateReadout(u: Float, v: Float) {
        let key = readoutKey(u: u, v: v)
        let stamp = bridge.snapshotStamp()
        if key == lastReadoutKey && stamp == lastReadoutStamp { return }
        if let readout = bridge.readout(u: u, v: v) {
            let next = readout.text
            if readoutText != next { readoutText = next }
            lastReadoutKey = key
            lastReadoutStamp = stamp
        } else {
            if readoutText != nil { readoutText = nil }
            lastReadoutKey = nil
            lastReadoutStamp = nil
        }
    }

    func clearReadout() {
        lastReadoutKey = nil
        lastReadoutStamp = nil
        if readoutText != nil { readoutText = nil }
    }

    func setZoom(_ z: Double, animated: Bool = false) {
        let clamped = min(max(z, 0.25), 8.0)
        let apply = {
            self.zoom = clamped
            if clamped <= 1.01 {
                self.panOffset = .zero
            }
        }
        if animated {
            withAnimation(EditorAnimation.controlSpring) { apply() }
        } else {
            apply()
        }
    }

    func toggleDoubleClickZoom() {
        setZoom(zoom > 1.05 ? 1.0 : 2.5, animated: true)
    }

    func toggleBefore() {
        showBefore.toggle()
        if showBefore { showSplit = false }
        refreshPreviewIfNeeded(force: true)
    }

    func toggleSplit() {
        showSplit.toggle()
        if showSplit { showBefore = false }
        refreshPreviewIfNeeded(force: true)
    }

    func toggleClipping() {
        let show = !showClipping
        showShadowClipping = show
        showHighlightClipping = show
        refreshPreviewIfNeeded(force: true)
    }

    func toggleShadowClipping() {
        showShadowClipping.toggle()
        refreshPreviewIfNeeded(force: true)
    }

    func toggleHighlightClipping() {
        showHighlightClipping.toggle()
        refreshPreviewIfNeeded(force: true)
    }

    // MARK: Canvas-facing compatibility (sibling views)

    /// No-argument commit of the stroke being painted (BurnOverlayView).
    func burnCommitStroke() {
        guard let stroke = pendingBurnStroke else { return }
        burnCommitStroke(stroke)
    }

    /// Eyedropper pick at a normalised point (EditorCanvasView).
    func pickWhiteBalance(uv: CGPoint) {
        pickingFilmBase = false
        handleEyedropperClick(u: Float(uv.x), v: Float(uv.y))
    }

    /// Film-base pick at a normalised point (EditorCanvasView).
    func pickFilmBase(uv: CGPoint) {
        pickingFilmBase = true
        handleEyedropperClick(u: Float(uv.x), v: Float(uv.y))
    }
}

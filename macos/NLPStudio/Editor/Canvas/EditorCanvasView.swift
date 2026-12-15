import AppKit
import SwiftUI

/// Full-bleed dark studio canvas. The photo's `imageRect` is fitted into
/// the unobstructed area below the top toolbar and left of the floating
/// inspector, then scaled by
/// `store.zoom` (1 = fit) and shifted by `store.panOffset`. At fit the
/// photo is pinned dead-centre; as soon as it is zoomed in, panning is
/// free and unclamped — the photo can be dragged anywhere, even clear of
/// the canvas edges, like Pixelmator. Zoom to Fit recentres it. While
/// zoomed in, a resize of the fit area (window/fullscreen, panels
/// showing or hiding) keeps the photo at the same on-screen size, so a
/// larger canvas reveals more of it instead of scaling it up.
/// Hosts the Metal preview, the AppKit gesture overlay, the active
/// tool's canvas overlay, the split divider and the Liquid Glass HUD.
struct EditorCanvasView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isDropTargeted = false
    /// Preview aspect/frame and crop the canvas is currently showing, so a
    /// crop-tool switch (cropped frame ↔ full frame) can keep the photo still.
    @State private var shownFramePath: String?
    @State private var shownCrop: [Float] = []
    @State private var shownCropTool = false

    private var loadState: ContentState<Bool> {
        if store.isLoading { return .loading }
        if let error = store.loadError { return .failed(error) }
        if store.hasOpenFrame { return .loaded(true) }
        return .empty
    }

    /// Floating panels overlay the canvas; the preview deliberately does not
    /// react to them opening or closing, so it stays put when toggled.
    private var leadingInset: CGFloat { 0 }

    private var trailingInset: CGFloat { 0 }

    /// The canvas ignores the top safe area (it extends under the unified
    /// window toolbar), so fit must reserve the toolbar's height or a
    /// height-filling photo starts under it. With document tabs the strip
    /// above the canvas already sits below the toolbar and the canvas does
    /// not ignore the safe area, so no extra inset is needed.
    private var topInset: CGFloat {
        store.isTabbedDocuments ? 0 : EditorMetrics.toolbarHeight
    }

    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            let fit = fitRect(in: size, aspect: imageAspect)
            let rect = imageRect(in: size)
            ZStack {
                EditorColor.canvas.ignoresSafeArea()
                ContentStateView(
                    state: loadState,
                    isDropTargeted: isDropTargeted,
                    onPrimaryAction: { store.openPanel() },
                    onRetry: { retryLoad() }
                ) { _ in
                    EditorPreviewSurface(store: store, imageRect: rect)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                #if DEBUG
                // SwiftUI previews have no GPU buffers; show the generated
                // fixture image in the fitted rect instead of an empty canvas.
                if let image = store.cpuPreviewImage, store.metalNeg == nil {
                    Image(nsImage: image)
                        .resizable()
                        .scaledToFit()
                        .frame(width: rect.width, height: rect.height)
                        .position(x: rect.midX, y: rect.midY)
                }
                #endif
                if store.hasOpenFrame {
                    CanvasGestureOverlay(
                        canPanDrag: store.activeTool == .adjust,
                        spacePanEnabled: store.activeTool == .heal || store.activeTool == .burn,
                        pickClickEnabled: store.activeTool == .whiteBalance,
                        doubleClickEnabled: store.activeTool == .adjust,
                        panAllowed: canPanPhoto,
                        splitDividerRect: splitDividerHitRect(in: rect),
                        onSplitDrag: { x in
                            guard rect.width > 0 else { return }
                            let p = (x - rect.minX) / rect.width
                            let position = Double(min(max(p, 0.02), 0.98))
                            if store.splitPosition != position { store.splitPosition = position }
                        },
                        onMagnify: { factor, point in applyZoom(factor: factor, around: point, canvasSize: size) },
                        onScrollWheel: { dx, dy, isCommand, point in handleScroll(dx: dx, dy: dy, isCommand: isCommand, at: point, canvasSize: size) },
                        onPanDelta: { dx, dy in
                            guard store.zoom > Self.fitZoomTolerance, dx != 0 || dy != 0 else { return }
                            store.panOffset.width += dx
                            store.panOffset.height += dy
                        },
                        onDoubleClick: { point in toggleDoubleClickZoom(at: point, canvasSize: size) },
                        onClick: { point in handlePickClick(at: point, rect: rect) },
                        onCursorMoved: { point in updateCursor(point, rect: rect) }
                    )
                    .contextMenu {
                        if store.activeTool == .adjust {
                            canvasContextMenu(canvasSize: size)
                        }
                    }
                    toolOverlay(imageRect: rect)
                    if store.showSplit && store.activeTool == .adjust { splitDivider(rect: rect) }
                    CanvasHudOverlay(store: store)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .padding(.leading, leadingInset)
                        .padding(.trailing, trailingInset)
                }
            }
            .clipped()
            .onChange(of: rect) { _, newRect in
                if store.lastImageRect != newRect { store.lastImageRect = newRect }
                // At fit the photo must be dead-centre; drop any stale pan.
                if store.zoom <= Self.fitZoomTolerance, store.panOffset != .zero {
                    store.panOffset = .zero
                }
            }
            .onChange(of: negSize) { old, new in
                anchorAcrossCropSwitch(from: old, to: new, canvas: size)
            }
            .onChange(of: fit) { oldFit, newFit in
                preserveAbsoluteSizeAcrossFitChange(from: oldFit, to: newFit)
            }
            .dropDestination(for: URL.self) { urls, _ in
                guard !urls.isEmpty else { return false }
                store.openPaths(urls)
                return true
            } isTargeted: { targeted in
                isDropTargeted = targeted
            }
        }
        .accessibilityIdentifier("editor-canvas")
    }

    private func retryLoad() { store.send("open_editor", ["index": store.currentIndex, "retry_if_failed": true]) }

    /// Aspect of the preview the Metal view is drawing (the cropped/turned
    /// output, so it changes when the crop tool shows the whole frame).
    private var imageAspect: CGFloat {
        guard let neg = store.metalNeg, neg.width > 0, neg.height > 0 else { return 3.0 / 2.0 }
        return CGFloat(neg.width) / CGFloat(neg.height)
    }

    private var negSize: CGSize? {
        guard let neg = store.metalNeg else { return nil }
        return CGSize(width: CGFloat(neg.width), height: CGFloat(neg.height))
    }

    private func fitRect(in size: CGSize, aspect: CGFloat) -> CGRect {
        CropViewport.fitRect(
            canvasSize: size,
            leadingInset: leadingInset,
            trailingInset: trailingInset,
            topInset: topInset,
            aspect: aspect,
            margin: Spacing.xl)
    }

    private func imageRect(in size: CGSize) -> CGRect {
        let fit = fitRect(in: size, aspect: imageAspect)
        let pan = appliedPan
        let scaled = CGSize(width: fit.width * CGFloat(store.zoom), height: fit.height * CGFloat(store.zoom))
        let center = CGPoint(x: fit.midX + pan.width, y: fit.midY + pan.height)
        return CGRect(x: center.x - scaled.width / 2, y: center.y - scaled.height / 2, width: scaled.width, height: scaled.height)
    }

    /// When leaving the crop tool swaps the preview back from the whole
    /// frame to the cropped one, the fitted rect changes even though the
    /// photo itself did not. Re-derive zoom/pan so the content that was on
    /// screen stays exactly where and at the size it was: only the sidebar
    /// and the crop UI change, the photo does not jump. Rotations,
    /// straighten and frame changes still refit as before.
    ///
    /// Entering crop is the opposite: `enterCrop()` snaps the photo to the
    /// middle at 100% (fit), so anchoring must not run in that direction or
    /// it would undo the snap.
    private func anchorAcrossCropSwitch(from old: CGSize?, to new: CGSize?, canvas: CGSize) {
        let path = store.editor?.frame.path
        let crop = currentPreviewCrop
        let cropTool = store.activeTool == .crop
        defer {
            shownFramePath = path
            shownCrop = crop
            shownCropTool = cropTool
        }
        guard let old, let new, old != new,
              old.width > 0, old.height > 0, new.width > 0, new.height > 0,
              path == shownFramePath,
              shownCropTool, !cropTool,
              crop != shownCrop else { return }
        let oldFit = fitRect(in: canvas, aspect: old.width / old.height)
        let oldWidth = oldFit.width * CGFloat(store.zoom)
        let oldHeight = oldFit.height * CGFloat(store.zoom)
        let oldRect = CGRect(
            x: oldFit.midX + appliedPan.width - oldWidth / 2,
            y: oldFit.midY + appliedPan.height - oldHeight / 2,
            width: oldWidth, height: oldHeight)
        guard let target = CropViewport.contentAnchoredRect(
            oldRect: oldRect, oldInsets: shownCrop, newInsets: crop) else { return }
        let newFit = fitRect(in: canvas, aspect: new.width / new.height)
        guard newFit.width > 0 else { return }
        let zoom = min(max(Double(target.width / newFit.width), 0.25), 8.0)
        if store.zoom != zoom { store.zoom = zoom }
        let pan = zoom > Self.fitZoomTolerance
            ? CGSize(width: target.midX - newFit.midX, height: target.midY - newFit.midY)
            : .zero
        if store.panOffset != pan { store.panOffset = pan }
    }

    /// The fit area changed size (window resized/fullscreen, a floating
    /// panel showed/hid): zoom is relative to fit, so re-derive it to keep
    /// a zoomed-in photo at the same on-screen size — the larger canvas
    /// then reveals more of the photo instead of scaling it up and leaving
    /// the same parts cut off. The pan offset (from the fit centre) is
    /// kept, so the photo's centre moves with the fit centre and more is
    /// revealed around the visible centre; only when the photo now fits
    /// (zoom back at fit) is the pan dropped and it recentres. A change of
    /// photo aspect is not a resize — crop switches, rotations and frame
    /// changes keep their existing handling — so it is skipped here.
    private func preserveAbsoluteSizeAcrossFitChange(from oldFit: CGRect, to newFit: CGRect) {
        guard oldFit.width > 0, oldFit.height > 0, newFit.width > 0, newFit.height > 0,
              abs(oldFit.width / oldFit.height - newFit.width / newFit.height) < 0.001
        else { return }
        let newZoom = CropViewport.zoomPreservingAbsoluteSize(
            oldZoom: store.zoom, oldFitSize: oldFit.size, newFitSize: newFit.size)
        guard newZoom != store.zoom else { return }
        store.zoom = newZoom
        if newZoom <= Self.fitZoomTolerance, store.panOffset != .zero { store.panOffset = .zero }
    }

    /// The crop the preview is currently rendered with: the crop tool shows
    /// the whole frame, everything else shows the committed crop.
    private var currentPreviewCrop: [Float] {
        store.activeTool == .crop ? [0, 0, 0, 0] : store.settings.crop
    }

    /// The photo is pinned to the centre at fit and can be panned freely —
    /// unclamped, clear of the canvas edges like Pixelmator — as soon as it
    /// is zoomed in past fit.
    private var appliedPan: CGSize {
        store.zoom > Self.fitZoomTolerance ? store.panOffset : .zero
    }

    private static let fitZoomTolerance: Double = CropViewport.fitZoomTolerance

    private var canPanPhoto: Bool {
        store.zoom > Self.fitZoomTolerance
    }

    @ViewBuilder
    private func toolOverlay(imageRect: CGRect) -> some View {
        switch store.activeTool {
        case .crop: CropOverlayView(store: store, imageRect: imageRect)
        case .heal: HealOverlayView(store: store, imageRect: imageRect)
        case .burn: BurnOverlayView(store: store, imageRect: imageRect)
        default: EmptyView()
        }
    }

    // Split divider (Adjust only, clamped 0.02...0.98)

    private static let splitHitWidth: CGFloat = max(Spacing.xl, EditorMetrics.iconButtonDiameter)

    private func splitDividerX(in rect: CGRect) -> CGFloat {
        rect.minX + rect.width * CGFloat(min(max(store.splitPosition, 0.02), 0.98))
    }

    /// SwiftUI input strip for the split divider, handed to the AppKit
    /// gesture overlay so drags on the handle move the divider instead of
    /// panning the canvas in Adjust.
    private func splitDividerHitRect(in rect: CGRect) -> CGRect? {
        guard store.showSplit, store.activeTool == .adjust, rect.width > 0, rect.height > 0
        else { return nil }
        let x = splitDividerX(in: rect)
        return CGRect(
            x: x - Self.splitHitWidth / 2, y: rect.minY,
            width: Self.splitHitWidth, height: rect.height)
    }

    private func splitDivider(rect: CGRect) -> some View {
        let x = splitDividerX(in: rect)
        return ZStack {
            Rectangle().fill(EditorColor.thumbBackground)
                .frame(width: EditorMetrics.hairlineWidth * 2, height: rect.height)
                .position(x: x, y: rect.midY)
            Circle().fill(EditorColor.panelBackground)
                .overlay {
                    Image(systemName: "arrow.left.and.right")
                        .appText(.micro)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                        .accessibilityHidden(true)
                }
                .frame(width: EditorMetrics.iconButtonDiameter, height: EditorMetrics.iconButtonDiameter)
                .glassEffect(.regular.interactive(), in: .circle)
                .position(x: x, y: rect.midY)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Before/After split position")
                .accessibilityValue("\(Int(store.splitPosition * 100))%")
                .accessibilityAdjustableAction { direction in
                    switch direction {
                    case .increment: store.splitPosition = min(store.splitPosition + 0.02, 0.98)
                    case .decrement: store.splitPosition = max(store.splitPosition - 0.02, 0.02)
                    @unknown default: break
                    }
                }
                .accessibilityIdentifier("split-divider-handle")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .allowsHitTesting(false)
        .accessibilityIdentifier("split-divider")
    }

    // Cursor, picking, zoom (about-cursor, free pan)

    private func updateCursor(_ point: CGPoint?, rect: CGRect) {
        guard let point, rect.contains(point), rect.width > 0, rect.height > 0 else {
            if store.cursorUV != nil || store.readoutText != nil {
                store.cursorUV = nil
                store.clearReadout()
            }
            return
        }
        let u = Float((point.x - rect.minX) / rect.width)
        let v = Float((point.y - rect.minY) / rect.height)
        let uv = CGPoint(x: CGFloat(u), y: CGFloat(v))
        let cursorChanged = store.cursorUV != uv
        if cursorChanged { store.cursorUV = uv }
        if store.activeTool == .crop {
            if store.readoutText != nil { store.clearReadout() }
            return
        }
        guard cursorChanged || store.readoutText == nil else { return }
        store.updateReadout(u: u, v: v)
    }

    private func handlePickClick(at point: CGPoint, rect: CGRect) {
        guard store.activeTool == .whiteBalance, rect.contains(point), rect.width > 0, rect.height > 0 else { return }
        store.handleEyedropperClick(u: Float((point.x - rect.minX) / rect.width),
                                     v: Float((point.y - rect.minY) / rect.height))
    }

    private func applyZoom(factor: Double, around point: CGPoint, canvasSize: CGSize) {
        let oldZoom = store.zoom
        let newZoom = min(max(oldZoom * factor, 0.25), 8.0)
        guard oldZoom > 0, abs(newZoom - oldZoom) > 1e-6 else { return }
        let fit = fitRect(in: canvasSize, aspect: imageAspect)
        let pan = appliedPan
        let oldCenter = CGPoint(x: fit.midX + pan.width, y: fit.midY + pan.height)
        let k = CGFloat(newZoom / oldZoom)
        let newCenter = CGPoint(x: point.x - (point.x - oldCenter.x) * k, y: point.y - (point.y - oldCenter.y) * k)
        store.zoom = newZoom
        let newPan: CGSize
        if newZoom > Self.fitZoomTolerance {
            newPan = CGSize(width: newCenter.x - fit.midX, height: newCenter.y - fit.midY)
        } else {
            newPan = .zero
        }
        if store.panOffset != newPan { store.panOffset = newPan }
    }

    private func handleScroll(dx: CGFloat, dy: CGFloat, isCommand: Bool, at point: CGPoint, canvasSize: CGSize) {
        if isCommand {
            applyZoom(factor: exp(Double(dy) * 0.008), around: point, canvasSize: canvasSize)
        } else {
            guard store.zoom > Self.fitZoomTolerance, dx != 0 || dy != 0 else { return }
            store.panOffset.width += dx
            store.panOffset.height += dy
        }
    }

    private func toggleDoubleClickZoom(at point: CGPoint, canvasSize: CGSize) {
        guard store.activeTool == .adjust else { return }
        if store.zoom > 1.05 {
            store.setZoom(1, animated: !reduceMotion)
        } else {
            withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) {
                applyZoom(factor: 2.5 / store.zoom, around: point, canvasSize: canvasSize)
            }
        }
    }

    // Right-click menu (mirrors src/app/editor/canvas/menu.rs)

    @ViewBuilder
    private func canvasContextMenu(canvasSize: CGSize) -> some View {
        Button("Auto crop") { store.enterCrop(); store.detectCrop() }
        Button("Crop & straighten…") { store.enterCrop() }
        Divider()
        Button("Rotate left") { store.rotate(clockwise: false) }
        Button("Rotate right") { store.rotate(clockwise: true) }
        Button("Flip horizontally") { store.flipHorizontal() }
        Divider()
        Button("Pick white balance") { store.selectTool(.whiteBalance) }
        Button("Pick film base") { store.startPickFilmBase() }
        Divider()
        Button { store.toggleBefore() } label: {
            HStack(spacing: Spacing.s) {
                Text("Before / after"); Spacer()
                if store.showBefore { Image(systemName: "checkmark") }
            }
        }
        Button { store.toggleSplit() } label: {
            HStack(spacing: Spacing.s) {
                Text("Split view"); Spacer()
                if store.showSplit { Image(systemName: "checkmark") }
            }
        }
        Button("Show clipping") { store.toggleClipping() }
            .disabled(!store.isConverted)
        Button(store.zoom > 1.01 ? "Zoom to fit" : "Zoom in") {
            if store.zoom > 1.01 {
                store.setZoom(1, animated: !reduceMotion)
            } else {
                let center = CGPoint(x: canvasSize.width / 2, y: canvasSize.height / 2)
                withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) {
                    applyZoom(factor: 2.0, around: center, canvasSize: canvasSize)
                }
            }
        }
        Divider()
        Button("Reset edits") { store.resetAllEdits() }
    }
}

/// Leaf so hot preview/Metal inputs only re-evaluate this surface instead of
/// the whole canvas while dragging sliders.
private struct EditorPreviewSurface: View {
    @Bindable var store: EditorStore
    let imageRect: CGRect

    var body: some View {
        MetalPreviewView(
            neg: store.metalNeg,
            view: store.metalView,
            local: store.metalLocal,
            beforeView: store.showSplit ? store.metalBeforeView : nil,
            beforeLocal: store.showSplit ? store.metalBeforeLocal : nil,
            splitPosition: store.showSplit ? Float(store.splitPosition) : nil,
            overlay: store.metalOverlay,
            imageRect: imageRect,
            straightenDegrees: store.activeTool == .crop ? store.cropState.angle : 0
        )
    }
}

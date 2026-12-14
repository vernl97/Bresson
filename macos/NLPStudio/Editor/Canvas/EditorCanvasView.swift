import SwiftUI

/// Full-bleed dark studio canvas. The photo's `imageRect` is fitted into
/// the unobstructed area left of the floating inspector, then scaled by
/// `store.zoom` (1 = fit) and shifted by `store.panOffset`. Panning is
/// bounded so the photo always covers the canvas: while the whole photo is
/// visible it stays pinned to the centre, and once zoomed past the canvas
/// it can be dragged only as far as its edges allow (no empty gaps).
/// Hosts the Metal preview, the AppKit gesture overlay, the active
/// tool's canvas overlay, the split divider and the Liquid Glass HUD.
struct EditorCanvasView: View {
    @Bindable var store: EditorStore
    @State private var isDropTargeted = false

    private var loadState: ContentState<Bool> {
        if store.isLoading { return .loading }
        if let error = store.loadError { return .failed(error) }
        if store.hasOpenFrame { return .loaded(true) }
        return .empty
    }

    private var leadingInset: CGFloat {
        (store.hasOpenFrame && store.showFilmstrip && !(store.roll?.frames.isEmpty ?? true))
            ? EditorMetrics.filmstripWidth + Spacing.m
            : 0
    }

    private var trailingInset: CGFloat {
        (store.hasOpenFrame && store.showInspector) ? EditorMetrics.inspectorWidth + Spacing.m : 0
    }

    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            let rect = imageRect(in: size)
            ZStack {
                EditorColor.canvas.ignoresSafeArea()
                ContentStateView(
                    state: loadState,
                    isDropTargeted: isDropTargeted,
                    onPrimaryAction: { store.openPanel() },
                    onRetry: { retryLoad() }
                ) { _ in
                    MetalPreviewView(
                        neg: store.metalNeg,
                        view: store.metalView,
                        local: store.metalLocal,
                        beforeView: store.showSplit ? store.metalBeforeView : nil,
                        beforeLocal: store.showSplit ? store.metalBeforeLocal : nil,
                        splitPosition: store.showSplit ? Float(store.splitPosition) : nil,
                        overlay: store.metalOverlay,
                        imageRect: rect
                    )
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if store.hasOpenFrame {
                    CanvasGestureOverlay(
                        canPanDrag: store.activeTool == .adjust,
                        spacePanEnabled: store.activeTool == .heal || store.activeTool == .burn,
                        pickClickEnabled: store.activeTool == .whiteBalance,
                        doubleClickEnabled: store.activeTool == .adjust,
                        panAllowed: canPanPhoto(in: size),
                        onMagnify: { factor, point in applyZoom(factor: factor, around: point, canvasSize: size) },
                        onScrollWheel: { dx, dy, isCommand, point in handleScroll(dx: dx, dy: dy, isCommand: isCommand, at: point, canvasSize: size) },
                        onPanDelta: { dx, dy in
                            let next = CGSize(width: store.panOffset.width + dx,
                                              height: store.panOffset.height + dy)
                            store.panOffset = clampPan(next, zoom: store.zoom, in: size)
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
                store.lastImageRect = newRect
                // Canvas resizes / zoom changes can leave a now-out-of-range
                // pan behind; fold it back into the allowed range.
                store.panOffset = clampPan(store.panOffset, zoom: store.zoom, in: size)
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

    private func visibleSize(in size: CGSize) -> CGSize {
        CGSize(width: max(size.width - leadingInset - trailingInset, 1), height: size.height)
    }

    private func fitRect(in size: CGSize) -> CGRect {
        let visible = visibleSize(in: size)
        let availW = max(visible.width - Spacing.xl * 2, 1)
        let availH = max(visible.height - Spacing.xl * 2, 1)
        let aspect: CGFloat = {
            guard let neg = store.metalNeg, neg.width > 0, neg.height > 0 else { return 3.0 / 2.0 }
            return CGFloat(neg.width) / CGFloat(neg.height)
        }()
        let fitSize: CGSize = availW / availH > aspect
            ? CGSize(width: availH * aspect, height: availH)
            : CGSize(width: availW, height: availW / aspect)
        return CGRect(x: leadingInset + (visible.width - fitSize.width) / 2, y: (visible.height - fitSize.height) / 2, width: fitSize.width, height: fitSize.height)
    }

    private func imageRect(in size: CGSize) -> CGRect {
        let fit = fitRect(in: size)
        let pan = clampPan(store.panOffset, zoom: store.zoom, in: size)
        let scaled = CGSize(width: fit.width * CGFloat(store.zoom), height: fit.height * CGFloat(store.zoom))
        let center = CGPoint(x: fit.midX + pan.width, y: fit.midY + pan.height)
        return CGRect(x: center.x - scaled.width / 2, y: center.y - scaled.height / 2, width: scaled.width, height: scaled.height)
    }

    /// Pan is bounded so the photo always covers the visible canvas: an axis
    /// that fits entirely is pinned to the centre, and an axis larger than
    /// the canvas can move only as far as its overflow. This makes panning
    /// a no-op while the whole photo is visible and keeps the photo centred.
    private func clampPan(_ offset: CGSize, zoom: Double, in size: CGSize) -> CGSize {
        let fit = fitRect(in: size)
        let visible = visibleSize(in: size)
        let slackX = max((fit.width * CGFloat(zoom) - visible.width) / 2, 0)
        let slackY = max((fit.height * CGFloat(zoom) - visible.height) / 2, 0)
        return CGSize(width: min(max(offset.width, -slackX), slackX),
                      height: min(max(offset.height, -slackY), slackY))
    }

    /// True only when the zoomed photo is larger than the canvas on at least
    /// one axis, i.e. when there is something to pan to.
    private func canPanPhoto(in size: CGSize) -> Bool {
        let fit = fitRect(in: size)
        let visible = visibleSize(in: size)
        return fit.width * CGFloat(store.zoom) > visible.width + 0.5
            || fit.height * CGFloat(store.zoom) > visible.height + 0.5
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

    private func splitDivider(rect: CGRect) -> some View {
        let x = rect.minX + rect.width * CGFloat(min(max(store.splitPosition, 0.02), 0.98))
        return ZStack {
            Rectangle().fill(EditorColor.thumbBackground)
                .frame(width: EditorMetrics.hairlineWidth * 2, height: rect.height)
                .position(x: x, y: rect.midY)
            Rectangle().fill(Color.clear)
                .frame(width: Spacing.xl, height: rect.height)
                .position(x: x, y: rect.midY)
                .gesture(DragGesture(minimumDistance: 0).onChanged { value in
                    guard rect.width > 0 else { return }
                    let p = (value.location.x - rect.minX) / rect.width
                    store.splitPosition = Double(min(max(p, 0.02), 0.98))
                })
            Circle().fill(EditorColor.panelBackground)
                .overlay {
                    Image(systemName: "arrow.left.and.right")
                        .appText(.micro)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                }
                .frame(width: EditorMetrics.iconButtonDiameter, height: EditorMetrics.iconButtonDiameter)
                .glassEffect(.regular.interactive(), in: .circle)
                .position(x: x, y: rect.midY)
                .accessibilityIdentifier("split-divider-handle")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityIdentifier("split-divider")
    }

    // Cursor, picking, zoom (about-cursor, free pan)

    private func updateCursor(_ point: CGPoint?, rect: CGRect) {
        guard let point, rect.contains(point), rect.width > 0, rect.height > 0 else {
            store.clearReadout()
            return
        }
        store.updateReadout(u: Float((point.x - rect.minX) / rect.width),
                            v: Float((point.y - rect.minY) / rect.height))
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
        let fit = fitRect(in: canvasSize)
        let oldCenter = CGPoint(x: fit.midX + CGFloat(store.panOffset.width), y: fit.midY + CGFloat(store.panOffset.height))
        let k = CGFloat(newZoom / oldZoom)
        let newCenter = CGPoint(x: point.x - (point.x - oldCenter.x) * k, y: point.y - (point.y - oldCenter.y) * k)
        store.zoom = newZoom
        store.panOffset = clampPan(CGSize(width: newCenter.x - fit.midX, height: newCenter.y - fit.midY),
                                   zoom: newZoom, in: canvasSize)
    }

    private func handleScroll(dx: CGFloat, dy: CGFloat, isCommand: Bool, at point: CGPoint, canvasSize: CGSize) {
        if isCommand {
            applyZoom(factor: exp(Double(dy) * 0.008), around: point, canvasSize: canvasSize)
        } else {
            let next = CGSize(width: store.panOffset.width + dx, height: store.panOffset.height + dy)
            store.panOffset = clampPan(next, zoom: store.zoom, in: canvasSize)
        }
    }

    private func toggleDoubleClickZoom(at point: CGPoint, canvasSize: CGSize) {
        guard store.activeTool == .adjust else { return }
        if store.zoom > 1.05 {
            store.setZoom(1, animated: true)
        } else {
            withAnimation(EditorAnimation.controlSpring) {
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
                store.setZoom(1, animated: true)
            } else {
                let center = CGPoint(x: canvasSize.width / 2, y: canvasSize.height / 2)
                withAnimation(EditorAnimation.controlSpring) {
                    applyZoom(factor: 2.0, around: center, canvasSize: canvasSize)
                }
            }
        }
        Divider()
        Button("Reset edits") { store.resetAllEdits() }
    }
}

import SwiftUI

/// Full-bleed dark studio canvas. The photo's `imageRect` is fitted into
/// the unobstructed area left of the floating inspector, then scaled by
/// `store.zoom` (1 = fit) and shifted by `store.panOffset`, so a zoomed
/// or panned photo glides cleanly underneath the translucent inspector.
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
                        canPanDrag: store.activeTool == .adjust && store.zoom > 1.01,
                        spacePanEnabled: (store.activeTool == .heal || store.activeTool == .burn) && store.zoom > 1.01,
                        pickClickEnabled: store.activeTool == .whiteBalance,
                        doubleClickEnabled: store.activeTool == .adjust,
                        onMagnify: { factor, point in applyZoom(factor: factor, around: point, canvasSize: size) },
                        onScrollWheel: { dx, dy, isCommand, point in handleScroll(dx: dx, dy: dy, isCommand: isCommand, at: point, canvasSize: size) },
                        onPanDelta: { dx, dy in
                            store.panOffset.width += dx
                            store.panOffset.height += dy
                            clampPan(canvasSize: size)
                        },
                        onDoubleClick: { point in toggleDoubleClickZoom(at: point, canvasSize: size) },
                        onClick: { point in handlePickClick(at: point, rect: rect) },
                        onCursorMoved: { point in updateCursor(point, rect: rect) }
                    )
                    toolOverlay(imageRect: rect)
                    if store.showSplit && store.activeTool == .adjust { splitDivider(rect: rect) }
                    CanvasHudOverlay(store: store)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .padding(.trailing, trailingInset)
                }
            }
            .clipped()
            .onChange(of: rect) { _, newRect in store.lastImageRect = newRect }
            .dropDestination(for: URL.self) { urls, _ in
                guard !urls.isEmpty else { return false }
                store.openPaths(urls)
                return true
            } isTargeted: { targeted in
                isDropTargeted = targeted
            }
            .modifier(ConditionalCanvasMenu(
                isEnabled: store.hasOpenFrame && store.activeTool == .adjust,
                items: canvasMenuItems(canvasSize: size)
            ))
        }
        .accessibilityIdentifier("editor-canvas")
    }

    private func retryLoad() { store.send("open_editor", ["index": store.currentIndex, "retry_if_failed": true]) }

    private func visibleSize(in size: CGSize) -> CGSize { CGSize(width: max(size.width - trailingInset, 1), height: size.height) }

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
        return CGRect(x: (visible.width - fitSize.width) / 2, y: (visible.height - fitSize.height) / 2, width: fitSize.width, height: fitSize.height)
    }

    private func imageRect(in size: CGSize) -> CGRect {
        let fit = fitRect(in: size)
        let scaled = CGSize(width: fit.width * CGFloat(store.zoom), height: fit.height * CGFloat(store.zoom))
        let center = CGPoint(x: fit.midX + CGFloat(store.panOffset.width), y: fit.midY + CGFloat(store.panOffset.height))
        return CGRect(x: center.x - scaled.width / 2, y: center.y - scaled.height / 2, width: scaled.width, height: scaled.height)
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

    // Cursor, picking, zoom (about-cursor, pan clamped to canvas)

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
        store.panOffset = CGSize(width: newCenter.x - fit.midX, height: newCenter.y - fit.midY)
        clampPan(canvasSize: canvasSize)
    }

    private func handleScroll(dx: CGFloat, dy: CGFloat, isCommand: Bool, at point: CGPoint, canvasSize: CGSize) {
        if isCommand {
            applyZoom(factor: exp(Double(dy) * 0.008), around: point, canvasSize: canvasSize)
        } else if store.zoom > 1.01 {
            store.panOffset.width += dx
            store.panOffset.height += dy
            clampPan(canvasSize: canvasSize)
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

    private func clampPan(canvasSize: CGSize) {
        let fit = fitRect(in: canvasSize)
        let visible = visibleSize(in: canvasSize)
        let imageSize = CGSize(width: fit.width * CGFloat(store.zoom), height: fit.height * CGFloat(store.zoom))
        let maxX = max((imageSize.width - visible.width) / 2, 0)
        let maxY = max((imageSize.height - visible.height) / 2, 0)
        store.panOffset.width = min(max(store.panOffset.width, -maxX), maxX)
        store.panOffset.height = min(max(store.panOffset.height, -maxY), maxY)
    }

    // Right-click menu (mirrors src/app/editor/canvas/menu.rs)

    private func canvasMenuItems(canvasSize: CGSize) -> [CanvasMenuItem] {
        [
            .action("Auto crop") { store.enterCrop(); store.detectCrop() },
            .action("Crop & straighten…") { store.enterCrop() },
            .separator,
            .action("Rotate left") { store.rotate(clockwise: false) },
            .action("Rotate right") { store.rotate(clockwise: true) },
            .action("Flip horizontally") { store.flipHorizontal() },
            .separator,
            .action("Pick white balance") { store.selectTool(.whiteBalance) },
            .action("Pick film base") { store.startPickFilmBase() },
            .separator,
            .check("Before / after", isOn: store.showBefore) { store.toggleBefore() },
            .check("Split view", isOn: store.showSplit) { store.toggleSplit() },
            .action("Show clipping", isEnabled: store.isConverted) { store.toggleClipping() },
            .action(store.zoom > 1.01 ? "Zoom to fit" : "Zoom in") {
                if store.zoom > 1.01 {
                    store.setZoom(1, animated: true)
                } else {
                    let center = CGPoint(x: canvasSize.width / 2, y: canvasSize.height / 2)
                    withAnimation(EditorAnimation.controlSpring) {
                        applyZoom(factor: 2.0, around: center, canvasSize: canvasSize)
                    }
                }
            },
            .separator,
            .action("Reset edits") { store.resetAllEdits() },
        ]
    }
}

/// One right-click menu row, so the menu can be built (or withheld)
/// without a `@ViewBuilder` context menu.
private enum CanvasMenuItem {
    case separator
    case action(String, isEnabled: Bool = true, perform: () -> Void)
    case check(String, isOn: Bool, perform: () -> Void)
}

private struct ConditionalCanvasMenu: ViewModifier {
    let isEnabled: Bool
    let items: [CanvasMenuItem]

    func body(content: Content) -> some View {
        if isEnabled {
            content.contextMenu {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    switch item {
                    case .separator: Divider()
                    case .action(let title, let enabled, let perform):
                        Button(title, action: perform).disabled(!enabled)
                    case .check(let title, let isOn, let perform):
                        Button(action: perform) {
                            HStack(spacing: Spacing.s) {
                                Text(title); Spacer()
                                if isOn { Image(systemName: "checkmark") }
                            }
                        }
                    }
                }
            }
        } else {
            content
        }
    }
}

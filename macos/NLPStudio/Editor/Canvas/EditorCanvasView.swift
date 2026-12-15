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
    @Environment(\.accessibilityReduceMotion) var reduceMotion
    @State private var isDropTargeted = false
    /// Preview aspect/frame and crop the canvas is currently showing, so a
    /// crop-tool switch (cropped frame ↔ full frame) can keep the photo still.
    @State var shownFramePath: String?
    @State var shownCrop: [Float] = []
    @State var shownCropTool = false

    private var loadState: ContentState<Bool> {
        if store.isLoading { return .loading }
        if let error = store.loadError { return .failed(error) }
        if store.hasOpenFrame { return .loaded(true) }
        return .empty
    }

    /// Floating panels overlay the canvas; the preview deliberately does not
    /// react to them opening or closing, so it stays put when toggled.
    var leadingInset: CGFloat { 0 }

    var trailingInset: CGFloat { 0 }

    /// The canvas ignores the top safe area (it extends under the unified
    /// window toolbar), so fit must reserve the toolbar's height or a
    /// height-filling photo starts under it. With document tabs the strip
    /// above the canvas already sits below the toolbar and the canvas does
    /// not ignore the safe area, so no extra inset is needed.
    var topInset: CGFloat {
        store.isTabbedDocuments ? 0 : EditorMetrics.toolbarHeight
    }

    static let fitZoomTolerance: Double = CropViewport.fitZoomTolerance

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
                        splitDividerRect: CanvasSplitDivider.hitRect(store: store, in: rect),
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
                            CanvasContextMenu(
                                store: store,
                                canvasSize: size,
                                reduceMotion: reduceMotion
                            ) { factor, point, canvas in
                                applyZoom(factor: factor, around: point, canvasSize: canvas)
                            }
                        }
                    }
                    CanvasToolOverlay(store: store, imageRect: rect)
                    if store.showSplit && store.activeTool == .adjust { CanvasSplitDivider(store: store, rect: rect) }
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
}

import AppKit
import SwiftUI

/// Transparent AppKit catcher over the Metal preview: trackpad pinch zoom
/// (about the cursor), ⌘-scroll zoom / 2-finger pan, free drag-pan in
/// Adjust (or with Space held in Heal/Burn) once zoomed past fit,
/// double-click zoom in Adjust, single-click eyedropper picking, and cursor
/// tracking for the live pixel readout and brush-ring previews. Points are
/// reported in SwiftUI canvas coordinates (origin top-left). The view only
/// captures the mouse while an interaction is armed, so tool overlays above
/// it keep their own gestures everywhere else.
struct CanvasGestureOverlay: NSViewRepresentable {
    /// Drag-pan is armed (Adjust tool).
    var canPanDrag: Bool = false
    /// Space-drag pan is armed (Heal/Burn); Space itself is read from the
    /// event flags at mouse-down time.
    var spacePanEnabled: Bool = false
    /// An eyedropper (white balance / film base) is picking.
    var pickClickEnabled: Bool = false
    /// Double-click zoom toggle (Adjust tool only).
    var doubleClickEnabled: Bool = false
    /// The photo is zoomed past fit, so panning is armed.
    var panAllowed: Bool = true
    /// Hit strip of the split-view divider in SwiftUI canvas coordinates
    /// (origin top-left). Dragging here moves the divider instead of panning.
    var splitDividerRect: CGRect? = nil
    /// New divider x in SwiftUI canvas coordinates while dragging it.
    var onSplitDrag: (CGFloat) -> Void = { _ in }

    var onMagnify: (Double, CGPoint) -> Void = { _, _ in }
    var onScrollWheel: (CGFloat, CGFloat, Bool, CGPoint) -> Void = { _, _, _, _ in }
    var onPanDelta: (CGFloat, CGFloat) -> Void = { _, _ in }
    var onDoubleClick: (CGPoint) -> Void = { _ in }
    var onClick: (CGPoint) -> Void = { _ in }
    var onCursorMoved: (CGPoint?) -> Void = { _ in }

    func makeNSView(context: Context) -> GestureNSView {
        let view = GestureNSView()
        update(view)
        return view
    }

    func updateNSView(_ nsView: GestureNSView, context: Context) {
        update(nsView)
    }

    private func update(_ view: GestureNSView) {
        view.canPanDrag = canPanDrag
        view.spacePanEnabled = spacePanEnabled
        view.pickClickEnabled = pickClickEnabled
        view.doubleClickEnabled = doubleClickEnabled
        view.panAllowed = panAllowed
        view.splitDividerRect = splitDividerRect
        view.onSplitDrag = onSplitDrag
        view.onMagnify = onMagnify
        view.onScrollWheel = onScrollWheel
        view.onPanDelta = onPanDelta
        view.onDoubleClick = onDoubleClick
        view.onClick = onClick
        view.onCursorMoved = onCursorMoved
    }

    final class GestureNSView: NSView {
        var canPanDrag = false
        var spacePanEnabled = false
        var pickClickEnabled = false
        var doubleClickEnabled = false
        var panAllowed = true
        var splitDividerRect: CGRect?
        var onSplitDrag: ((CGFloat) -> Void)?
        var onMagnify: ((Double, CGPoint) -> Void)?
        var onScrollWheel: ((CGFloat, CGFloat, Bool, CGPoint) -> Void)?
        var onPanDelta: ((CGFloat, CGFloat) -> Void)?
        var onDoubleClick: ((CGPoint) -> Void)?
        var onClick: ((CGPoint) -> Void)?
        var onCursorMoved: ((CGPoint?) -> Void)?

        private var lastDragPoint: NSPoint?
        private var draggingSplit = false
        private var trackingAreaRef: NSTrackingArea?
        private var lastCursor: NSCursor?

        override var acceptsFirstResponder: Bool { true }

        /// Space held, tracked by key events (it is not a modifier flag).
        private var isSpaceHeld = false
        private var spaceMonitor: Any?
        private var gestureMonitor: Any?

        override init(frame frameRect: NSRect) {
            super.init(frame: frameRect)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

        isolated deinit {
            removeMonitors()
        }

        private func installMonitors() {
            if spaceMonitor == nil {
                spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { [weak self] event in
                    if event.keyCode == 49 { self?.isSpaceHeld = event.type == .keyDown }
                    return event
                }
            }
            if gestureMonitor == nil {
                gestureMonitor = NSEvent.addLocalMonitorForEvents(matching: [.magnify, .scrollWheel]) { [weak self] event in
                    guard let self, self.window != nil, event.window === self.window else { return event }
                    // Ignore events when a sheet is presented or pointer is outside our canvas view
                    if !(self.window?.sheets.isEmpty ?? true) { return event }
                    let local = self.convert(event.locationInWindow, from: nil)
                    guard self.bounds.contains(local),
                          !self.isInTitlebar(localPoint: local) else { return event }
                    // Let ScrollViews (e.g. floating inspector or filmstrip) above us handle their own scroll/magnify
                    if let hit = self.window?.contentView?.hitTest(event.locationInWindow),
                       hit !== self, !hit.isDescendant(of: self), !self.isDescendant(of: hit) {
                        // Allow events over MetalPreviewView / canvas overlays, skip NSScrollView / NSControl
                        var cursor: NSView? = hit
                        while let v = cursor {
                            if v is NSScrollView || v is NSControl { return event }
                            cursor = v.superview
                        }
                    }
                    if event.type == .magnify {
                        self.handleMagnifyEvent(event)
                        return nil
                    } else if event.type == .scrollWheel {
                        self.handleScrollEvent(event)
                        return nil
                    }
                    return event
                }
            }
        }

        private func removeMonitors() {
            if let spaceMonitor {
                NSEvent.removeMonitor(spaceMonitor)
                self.spaceMonitor = nil
            }
            if let gestureMonitor {
                NSEvent.removeMonitor(gestureMonitor)
                self.gestureMonitor = nil
            }
        }

        private var spaceHeld: Bool { isSpaceHeld }

        /// Capture the mouse only while pan/pick/double-click is armed;
        /// otherwise let the tool overlays above take every event.
        private var isCapturing: Bool {
            pickClickEnabled || canPanDrag || doubleClickEnabled
                || (spacePanEnabled && spaceHeld)
        }

        /// The canvas extends under the unified window toolbar in windowed
        /// mode. That band belongs to the titlebar: dragging it must move the
        /// window (not pan the photo) and clicks there must not pick/zoom.
        /// Zero in full screen, where there is no titlebar to drag.
        private func isInTitlebar(localPoint: NSPoint) -> Bool {
            guard let window, !window.styleMask.contains(.fullScreen) else { return false }
            let content = convert(window.contentLayoutRect, from: nil)
            return localPoint.y > content.maxY
        }

        /// Local AppKit point lies on the split divider's SwiftUI hit strip.
        private func isOnSplitDivider(localPoint: NSPoint) -> Bool {
            guard let rect = splitDividerRect else { return false }
            return rect.contains(flipped(localPoint))
        }

        override func hitTest(_ point: NSPoint) -> NSView? {
            // Hit-testing points are in the superview's coordinates; convert
            // to local before testing the titlebar band.
            let local = superview.map { convert(point, from: $0) } ?? point
            // Always catch the titlebar band so the window can be dragged
            // regardless of the active tool, without capturing the rest of
            // the canvas unless an interaction is armed.
            if isInTitlebar(localPoint: local) { return super.hitTest(point) }
            guard isCapturing else { return nil }
            return super.hitTest(point)
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if window != nil {
                installMonitors()
                installTrackingArea()
            } else {
                removeMonitors()
            }
        }

        override func updateTrackingAreas() {
            super.updateTrackingAreas()
            installTrackingArea()
        }

        private func installTrackingArea() {
            if let trackingAreaRef {
                removeTrackingArea(trackingAreaRef)
            }
            let area = NSTrackingArea(
                rect: bounds,
                options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                owner: self,
                userInfo: nil
            )
            addTrackingArea(area)
            trackingAreaRef = area
        }

        /// AppKit view coordinates (origin bottom-left) to SwiftUI canvas
        /// coordinates (origin top-left).
        private func flipped(_ point: NSPoint) -> CGPoint {
            CGPoint(x: point.x, y: bounds.height - point.y)
        }

        private func flippedLocation(of event: NSEvent) -> CGPoint {
            flipped(convert(event.locationInWindow, from: nil))
        }

        private func handleMagnifyEvent(_ event: NSEvent) {
            // In AppKit, NSEvent.magnification is already an incremental delta
            // since the previous event (not cumulative). exp(delta) gives smooth,
            // symmetric multiplicative scaling matching Preview / Pixelmator Pro.
            let delta = Double(event.magnification)
            guard delta != 0, delta.isFinite else { return }
            let factor = exp(delta)
            guard factor > 0, factor.isFinite else { return }
            onMagnify?(factor, flippedLocation(of: event))
        }

        private func handleScrollEvent(_ event: NSEvent) {
            let isCommand = event.modifierFlags.contains(.command)
            let dx = event.hasPreciseScrollingDeltas ? event.scrollingDeltaX : event.scrollingDeltaX * 10
            let dy = event.hasPreciseScrollingDeltas ? event.scrollingDeltaY : event.scrollingDeltaY * 10
            onScrollWheel?(dx, dy, isCommand, flippedLocation(of: event))
        }

        override func magnify(with event: NSEvent) {
            handleMagnifyEvent(event)
        }

        override func scrollWheel(with event: NSEvent) {
            handleScrollEvent(event)
        }

        private func applyCursor(_ cursor: NSCursor) {
            guard lastCursor !== cursor else { return }
            lastCursor = cursor
            cursor.set()
        }

        override func mouseDown(with event: NSEvent) {
            window?.makeFirstResponder(self)
            let local = convert(event.locationInWindow, from: nil)
            if isInTitlebar(localPoint: local) {
                if event.clickCount == 2 {
                    window?.performZoom(nil)
                } else {
                    window?.performDrag(with: event)
                }
                return
            }
            if isOnSplitDivider(localPoint: local) {
                draggingSplit = true
                lastDragPoint = nil
                onSplitDrag?(flippedLocation(of: event).x)
                return
            }
            if event.clickCount == 2 {
                if doubleClickEnabled {
                    onDoubleClick?(flippedLocation(of: event))
                }
                lastDragPoint = nil
                return
            }
            if pickClickEnabled {
                onClick?(flippedLocation(of: event))
                lastDragPoint = nil
                return
            }
            if (canPanDrag || (spacePanEnabled && spaceHeld)) && panAllowed {
                lastDragPoint = event.locationInWindow
                applyCursor(.closedHand)
            }
        }

        override func mouseDragged(with event: NSEvent) {
            if draggingSplit {
                onSplitDrag?(flippedLocation(of: event).x)
                return
            }
            guard let prev = lastDragPoint else {
                super.mouseDragged(with: event)
                return
            }
            let cur = event.locationInWindow
            // Window Y grows upward; SwiftUI canvas Y grows downward.
            onPanDelta?(cur.x - prev.x, -(cur.y - prev.y))
            lastDragPoint = cur
        }

        override func mouseUp(with event: NSEvent) {
            if draggingSplit {
                draggingSplit = false
                return
            }
            if lastDragPoint != nil {
                lastDragPoint = nil
                NSCursor.pop()
                lastCursor = nil
            }
            super.mouseUp(with: event)
        }

        override func mouseMoved(with event: NSEvent) {
            let local = convert(event.locationInWindow, from: nil)
            if isInTitlebar(localPoint: local) {
                onCursorMoved?(nil)
                applyCursor(.arrow)
                return
            }
            onCursorMoved?(flippedLocation(of: event))
            if isOnSplitDivider(localPoint: local) {
                applyCursor(.resizeLeftRight)
            } else if canPanDrag && panAllowed {
                applyCursor(.openHand)
            } else if canPanDrag {
                applyCursor(.arrow)
            } else if pickClickEnabled {
                applyCursor(.crosshair)
            }
        }

        override func mouseEntered(with event: NSEvent) {
            let local = convert(event.locationInWindow, from: nil)
            guard !isInTitlebar(localPoint: local) else {
                onCursorMoved?(nil)
                return
            }
            onCursorMoved?(flippedLocation(of: event))
        }

        override func mouseExited(with event: NSEvent) {
            lastCursor = nil
            onCursorMoved?(nil)
        }
    }
}

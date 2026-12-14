import AppKit
import SwiftUI

/// Transparent AppKit catcher over the Metal preview: trackpad pinch zoom
/// (about the cursor), ⌘-scroll zoom / 2-finger pan, drag-pan in Adjust
/// (or with Space held in Heal/Burn) when the photo overflows the canvas,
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
    /// The photo overflows the canvas, so panning can actually move it.
    var panAllowed: Bool = true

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
        var onMagnify: ((Double, CGPoint) -> Void)?
        var onScrollWheel: ((CGFloat, CGFloat, Bool, CGPoint) -> Void)?
        var onPanDelta: ((CGFloat, CGFloat) -> Void)?
        var onDoubleClick: ((CGPoint) -> Void)?
        var onClick: ((CGPoint) -> Void)?
        var onCursorMoved: ((CGPoint?) -> Void)?

        private var lastDragPoint: NSPoint?
        private var trackingAreaRef: NSTrackingArea?

        override var acceptsFirstResponder: Bool { true }

        /// Space held, tracked by key events (it is not a modifier flag).
        private var isSpaceHeld = false
        private var spaceMonitor: Any?
        private var gestureMonitor: Any?

        override init(frame frameRect: NSRect) {
            super.init(frame: frameRect)
            spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { [weak self] event in
                if event.keyCode == 49 { self?.isSpaceHeld = event.type == .keyDown }
                return event
            }
            gestureMonitor = NSEvent.addLocalMonitorForEvents(matching: [.magnify, .scrollWheel]) { [weak self] event in
                guard let self, self.window != nil, event.window === self.window else { return event }
                // Ignore events when a sheet is presented or pointer is outside our canvas view
                if !(self.window?.sheets.isEmpty ?? true) { return event }
                let local = self.convert(event.locationInWindow, from: nil)
                guard self.bounds.contains(local) else { return event }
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

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

        isolated deinit {
            if let spaceMonitor { NSEvent.removeMonitor(spaceMonitor) }
            if let gestureMonitor { NSEvent.removeMonitor(gestureMonitor) }
        }

        private var spaceHeld: Bool { isSpaceHeld }

        /// Capture the mouse only while pan/pick/double-click is armed;
        /// otherwise let the tool overlays above take every event.
        private var isCapturing: Bool {
            pickClickEnabled || canPanDrag || doubleClickEnabled
                || (spacePanEnabled && spaceHeld)
        }

        override func hitTest(_ point: NSPoint) -> NSView? {
            guard isCapturing else { return nil }
            return super.hitTest(point)
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            installTrackingArea()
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

        override func mouseDown(with event: NSEvent) {
            window?.makeFirstResponder(self)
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
                NSCursor.closedHand.set()
            }
        }

        override func mouseDragged(with event: NSEvent) {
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
            if lastDragPoint != nil {
                lastDragPoint = nil
                NSCursor.pop()
            }
            super.mouseUp(with: event)
        }

        override func mouseMoved(with event: NSEvent) {
            onCursorMoved?(flippedLocation(of: event))
            if canPanDrag && panAllowed {
                NSCursor.openHand.set()
            } else if canPanDrag {
                NSCursor.arrow.set()
            } else if pickClickEnabled {
                NSCursor.crosshair.set()
            }
        }

        override func mouseEntered(with event: NSEvent) {
            onCursorMoved?(flippedLocation(of: event))
        }

        override func mouseExited(with event: NSEvent) {
            onCursorMoved?(nil)
        }
    }
}

import SwiftUI

/// Before/After split divider (Adjust only, clamped 0.02...0.98).
struct CanvasSplitDivider: View {
    @Bindable var store: EditorStore
    let rect: CGRect

    private static let hitWidth: CGFloat = max(Spacing.xl, EditorMetrics.iconButtonDiameter)

    static func xPosition(store: EditorStore, in rect: CGRect) -> CGFloat {
        rect.minX + rect.width * CGFloat(min(max(store.splitPosition, 0.02), 0.98))
    }

    /// SwiftUI input strip for the split divider, handed to the AppKit
    /// gesture overlay so drags on the handle move the divider instead of
    /// panning the canvas in Adjust.
    static func hitRect(store: EditorStore, in rect: CGRect) -> CGRect? {
        guard store.showSplit, store.activeTool == .adjust, rect.width > 0, rect.height > 0
        else { return nil }
        let x = xPosition(store: store, in: rect)
        return CGRect(
            x: x - hitWidth / 2, y: rect.minY,
            width: hitWidth, height: rect.height)
    }

    var body: some View {
        let x = Self.xPosition(store: store, in: rect)
        ZStack {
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
}

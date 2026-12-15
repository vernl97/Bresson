import AppKit
import SwiftUI

/// One frame in the roll grid, styled after Apple Photos / Photomator on
/// macOS 26: borderless photo floating directly on the dark studio canvas
/// with continuous rounded corners, a tight coral-pink selection ring,
/// floating translucent flag badges on hover/flag, and a quiet caption below.
struct RollFrameTileView: View {
    @Bindable var store: EditorStore
    let index: Int
    let frame: WireFrameSummary
    let isSelected: Bool
    let isActive: Bool
    let rollFrameCount: Int
    let filter: String

    @State private var isHovered = false

    private let statusRingDiameter: CGFloat = 6

    var body: some View {
        VStack(spacing: Spacing.xs + 2) {
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .overlay {
                    RollFrameThumbnailView(
                        store: store,
                        index: index,
                        frame: frame,
                        isHovered: isHovered,
                        isSelected: isSelected,
                        isActive: isActive,
                        filter: filter
                    )
                }

            captionRow
        }
        .contentShape(Rectangle())
        .onHover { isHovered = $0 }
        .simultaneousGesture(
            TapGesture(count: 2).onEnded { store.selectFrame(index) }
        )
        .onTapGesture {
            let modifiers = NSEvent.modifierFlags
            store.selectFrameInGrid(
                index,
                shift: modifiers.contains(.shift),
                command: modifiers.contains(.command)
            )
        }
        .contextMenu { contextMenu }
        .animation(EditorAnimation.controlSpring, value: isHovered)
        .animation(EditorAnimation.controlSpring, value: isSelected)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction {
            store.selectFrameInGrid(index, shift: false, command: false)
        }
        .accessibilityAction(named: "Open in Editor") { store.selectFrame(index) }
        .accessibilityLabel(frame.name)
        .accessibilityIdentifier("roll-frame-\(index)")
    }

    // MARK: - Caption

    private var captionRow: some View {
        HStack(spacing: Spacing.xs) {
            Text((index + 1), format: .number.grouping(.never).precision(.integerLength(2...)))
                .appText(.hudBadge)
                .foregroundStyle(
                    isSelected
                        ? EditorColor.foregroundPrimary
                        : (isHovered ? EditorColor.foregroundSecondary : EditorColor.foregroundTertiary)
                )

            if isHovered || isSelected {
                Text(frame.name)
                    .appText(.caption.original)
                    .foregroundStyle(EditorColor.foregroundTertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }

            statusDots
        }
        .frame(height: 16)
        .padding(.horizontal, Spacing.xs)
    }

    @ViewBuilder
    private var statusDots: some View {
        HStack(spacing: Spacing.xxs) {
            if frame.exporting {
                Circle()
                    .fill(EditorColor.statusWarn)
                    .frame(width: EditorMetrics.modifiedDotDiameter, height: EditorMetrics.modifiedDotDiameter)
                    .accessibilityLabel("Exporting")
            }
            if isConverting {
                Circle()
                    .fill(EditorColor.foregroundTertiary)
                    .frame(width: EditorMetrics.modifiedDotDiameter, height: EditorMetrics.modifiedDotDiameter)
                    .accessibilityLabel("Converting")
            }
            if !frame.converted {
                Circle()
                    .strokeBorder(EditorColor.foregroundTertiary, lineWidth: EditorMetrics.hairlineWidth)
                    .frame(width: statusRingDiameter, height: statusRingDiameter)
                    .accessibilityLabel("Not converted")
            } else if !frame.is_roll && rollFrameCount > 0 {
                Circle()
                    .fill(EditorColor.foregroundTertiary)
                    .frame(width: EditorMetrics.modifiedDotDiameter, height: EditorMetrics.modifiedDotDiameter)
                    .accessibilityLabel("Excluded from roll balance")
            }
        }
    }

    // MARK: - Context menu

    private var contextMenu: some View {
        Group {
            Button("Open in Editor") { store.selectFrame(index) }
            Divider()
            Button("Pick") { applyFlag(.pick) }
            Button("Reject") { applyFlag(.reject) }
            Button("Unflag") { applyFlag(.none) }
            Divider()
            Button("Convert…") { store.openConvertFor(actionTargets) }
            Button("Export…") { store.openExportFor(actionTargets) }
            Divider()
            Button("Detect Frame") { store.detectFrames(actionTargets) }
            Button("Rotate Left") { store.rotateFrames(actionTargets, clockwise: false) }
            Button("Rotate Right") { store.rotateFrames(actionTargets, clockwise: true) }
            Divider()
            Button("Copy Settings") { store.copySettings() }
            Button("Paste Settings") { store.pasteSettings() }
                .disabled(!(store.roll?.has_clipboard ?? false))
            Divider()
            Button("Unconvert") { store.unconvertFrames(actionTargets) }
        }
    }

    // MARK: - Helpers

    private var isConverting: Bool {
        frame.auto == "queued" || frame.convert_pending
    }

    private var actionTargets: [Int] {
        isSelected ? (store.roll?.selected ?? [index]) : [index]
    }

    private func toggleFlag(_ flag: WireFlag) {
        applyFlag(frame.flag == flag ? .none : flag)
    }

    private func applyFlag(_ flag: WireFlag) {
        store.flagFrames(actionTargets, flag: flag)
    }
}

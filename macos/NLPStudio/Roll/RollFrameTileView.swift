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

/// Leaf view that owns the thumbnail dictionary lookup so a change to any
/// thumbnail re-evaluates only this tile's photo surface, not the whole tile
/// body (gestures/context menu/caption).
private struct RollFrameThumbnailView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let index: Int
    let frame: WireFrameSummary
    let isHovered: Bool
    let isSelected: Bool
    let isActive: Bool
    let filter: String

    private let flagSlot: CGFloat = 20
    private let rejectedDimOpacity: Double = 0.40

    var body: some View {
        ZStack {
            if let image = thumbImage {
                photoSurface(image)
            } else {
                placeholderSurface
                    .accessibilityHidden(true)
            }
        }
        .padding(4)
        .scaleEffect(isHovered && !reduceMotion ? 1.015 : 1.0)
        .task(id: thumbId) {
            if let id = thumbId { store.requestThumbnail(id) }
        }
    }

    private func photoSurface(_ image: NSImage) -> some View {
        Image(nsImage: image)
            .resizable()
            .scaledToFit()
            .clipShape(RoundedRectangle(cornerRadius: Radius.m, style: .continuous))
            .accessibilityHidden(true)
            .overlay {
                RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
                    .strokeBorder(
                        isHovered ? EditorColor.frameTileHoverRim : EditorColor.frameTileRestRim,
                        lineWidth: 0.75
                    )
            }
            .overlay(alignment: .topTrailing) {
                if isHovered || frame.flag != .none {
                    flagBadge
                        .padding(Spacing.xs + 2)
                        .transition(reduceMotion ? AnyTransition.opacity
                            : .opacity.combined(with: .scale(scale: 0.92)))
                }
            }
            .opacity(isRejectedHidden ? rejectedDimOpacity : 1)
            .shadow(color: EditorColor.frameTileShadow, radius: 8, y: 3)
            .overlay {
                if isSelected {
                    RoundedRectangle(cornerRadius: Radius.m + 3, style: .continuous)
                        .strokeBorder(
                            isActive ? EditorColor.accent : EditorColor.accent.opacity(0.65),
                            lineWidth: isActive ? 2.5 : 2.0
                        )
                        .padding(-4)
                }
            }
    }

    private var placeholderSurface: some View {
        RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
            .fill(EditorColor.cardBackground)
            .aspectRatio(3 / 2, contentMode: .fit)
            .overlay {
                if frame.proxy.kind == "failed" {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .appText(.panelSymbol)
                        .foregroundStyle(EditorColor.statusWarn)
                } else {
                    Image(systemName: "film")
                        .appText(.panelSymbol)
                        .foregroundStyle(EditorColor.foregroundTertiary)
                }
            }
            .overlay {
                if isSelected {
                    RoundedRectangle(cornerRadius: Radius.m + 3, style: .continuous)
                        .strokeBorder(
                            isActive ? EditorColor.accent : EditorColor.accent.opacity(0.65),
                            lineWidth: isActive ? 2.5 : 2.0
                        )
                        .padding(-4)
                }
            }
    }

    // MARK: - Floating Flag Badge

    private var flagBadge: some View {
        HStack(spacing: Spacing.xxs) {
            if isHovered || frame.flag == .pick {
                flagButton(.pick)
            }
            if isHovered || frame.flag == .reject {
                flagButton(.reject)
            }
        }
        .padding(.horizontal, Spacing.xs)
        .padding(.vertical, Spacing.xxs)
        .background(
            Capsule()
                .fill(EditorColor.flagBadgeBackground)
                .overlay(Capsule().strokeBorder(EditorColor.flagBadgeHairline, lineWidth: 0.5))
        )
    }

    @ViewBuilder
    private func flagButton(_ flag: WireFlag) -> some View {
        let isOn = frame.flag == flag
        let symbol: String = switch flag {
        case .pick: isOn ? "flag.fill" : "flag"
        case .reject: isOn ? "xmark.circle.fill" : "xmark.circle"
        case .none: "flag"
        }
        let tint: Color = switch flag {
        case .pick: isOn ? EditorColor.statusPick : EditorColor.foregroundPrimary.opacity(0.85)
        case .reject: isOn ? EditorColor.statusReject : EditorColor.foregroundPrimary.opacity(0.85)
        case .none: EditorColor.foregroundSecondary
        }

        Button { toggleFlag(flag) } label: {
            Image(systemName: symbol)
                .appText(.micro)
                .foregroundStyle(tint)
                .frame(width: flagSlot, height: flagSlot)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(flag == .pick ? "Pick (P)" : "Reject (X)")
        .accessibilityLabel(flag == .pick ? "Pick" : "Reject")
    }

    // MARK: - Helpers

    private var isRejectedHidden: Bool {
        frame.flag == .reject && filter != "rejected"
    }

    private var actionTargets: [Int] {
        isSelected ? (store.roll?.selected ?? [index]) : [index]
    }

    private var thumbId: UInt64? {
        store.showNegatives
            ? (frame.thumb_neg_id ?? frame.thumb_id)
            : frame.thumb_id
    }

    private var thumbImage: NSImage? {
        guard let id = thumbId else { return nil }
        return store.thumbnailImage(id)
    }

    private func toggleFlag(_ flag: WireFlag) {
        applyFlag(frame.flag == flag ? .none : flag)
    }

    private func applyFlag(_ flag: WireFlag) {
        store.flagFrames(actionTargets, flag: flag)
    }
}

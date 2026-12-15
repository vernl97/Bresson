import AppKit
import SwiftUI

/// Full-window Quick Look for the roll grid: the selected frame over a
/// dark scrim, with a floating Liquid Glass pill for stepping, flagging,
/// rotating, editing and closing. Tapping the scrim dismisses.
struct RollQuickLookOverlay: View {
    @Bindable var store: EditorStore

    var body: some View {
        if let idx = store.quickLookIndex,
           let frames = store.roll?.frames,
           frames.indices.contains(idx) {
            overlay(index: idx, frame: frames[idx])
        }
    }

    private func overlay(index: Int, frame: WireFrameSummary) -> some View {
        ZStack {
            Button {
                store.quickLookIndex = nil
            } label: {
                EditorColor.scrim
                    .ignoresSafeArea()
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close Quick Look")

            QuickLookPreviewImage(store: store, frame: frame)
                .onTapGesture { /* swallow: only the scrim dismisses */ }
                .padding(.horizontal, Spacing.xl * 2)
                .padding(.vertical, EditorMetrics.toolbarHeight * 2)

            VStack {
                Spacer()
                actionPill(index: index, frame: frame)
                    .padding(Spacing.xl)
            }
        }
        .accessibilityIdentifier("roll-quick-look")
    }

    // MARK: - Action pill

    private func actionPill(index: Int, frame: WireFrameSummary) -> some View {
        HStack(spacing: Spacing.s) {
            Text((index + 1), format: .number.grouping(.never).precision(.integerLength(2...)))
                .appText(.hudBadge)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .padding(.horizontal, Spacing.s)
                .padding(.vertical, Spacing.xxs)
                .background {
                    Capsule(style: .continuous).fill(EditorColor.controlSurface)
                }

            Text(frame.name)
                .appText(.caption.original)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: EditorMetrics.toastMaxWidth / 2, alignment: .leading)

            divider

            RollBarIconButton(symbol: "chevron.left", help: "Previous Frame") {
                store.stepQuickLook(-1)
            }
            RollBarIconButton(symbol: "chevron.right", help: "Next Frame") {
                store.stepQuickLook(1)
            }

            RollBarIconButton(
                symbol: frame.flag == .pick ? "flag.fill" : "flag",
                tint: frame.flag == .pick ? EditorColor.statusPick : EditorColor.foregroundSecondary,
                help: "Pick"
            ) {
                toggleFlag(.pick, index: index, frame: frame)
            }

            RollBarIconButton(
                symbol: frame.flag == .reject ? "xmark.circle.fill" : "xmark.circle",
                tint: frame.flag == .reject ? EditorColor.statusReject : EditorColor.foregroundSecondary,
                help: "Reject"
            ) {
                toggleFlag(.reject, index: index, frame: frame)
            }

            RollBarIconButton(symbol: "rotate.left", help: "Rotate Left") {
                store.rotateFrames([index], clockwise: false)
            }

            Button {
                store.quickLookIndex = nil
                store.selectFrame(index)
            } label: {
                Label("Edit", systemImage: "pencil")
            }
            .buttonStyle(PixelmatorPrimaryButtonStyle(isCompact: true))
            .accessibilityIdentifier("roll-quick-look-edit")

            RollBarIconButton(symbol: "xmark", help: "Close") {
                store.quickLookIndex = nil
            }
        }
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, Spacing.s)
        .glassEffect(.regular, in: .capsule)
        .accessibilityIdentifier("roll-quick-look-pill")
    }

    // MARK: - Helpers

    private var divider: some View {
        Rectangle()
            .fill(EditorColor.controlHairline)
            .frame(width: EditorMetrics.hairlineWidth, height: Spacing.l)
    }

    private func toggleFlag(_ flag: WireFlag, index: Int, frame: WireFrameSummary) {
        store.flagFrames([index], flag: frame.flag == flag ? .none : flag)
    }
}

/// Leaf view owning the thumbnail lookup for Quick Look so thumbnail churn
/// does not re-evaluate the overlay scrim and action pill.
private struct QuickLookPreviewImage: View {
    let store: EditorStore
    let frame: WireFrameSummary

    var body: some View {
        Group {
            if let image = thumbImage {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
                    .shadow(
                        color: EditorColor.thumbShadow,
                        radius: EditorMetrics.toastShadowRadius,
                        y: EditorMetrics.toastShadowYOffset
                    )
                    .accessibilityLabel(frame.name)
                    .accessibilityIdentifier("roll-quick-look-image")
            } else {
                Image(systemName: "film")
                    .appText(.toolbarSymbol)
                    .foregroundStyle(EditorColor.foregroundTertiary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel("Loading \(frame.name)")
            }
        }
        .task(id: thumbId) {
            if let id = thumbId { store.requestThumbnail(id) }
        }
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
}

import SwiftUI

/// Center filter-pill switcher for the Roll View unified toolbar,
/// visually consistent with the Editor's neutral macOS 26 controls.
struct RollFilterPills: View {
    @Bindable var store: EditorStore

    var body: some View {
        let counts = store.rollFilterCounts
        let active = store.roll?.filter ?? "all"
        HStack(spacing: Spacing.xxs) {
            pill("all", label: "All \(counts.all)", active: active == "all", tip: "Every frame of the roll")
            pill("picks", label: "Picks \(counts.picks)", active: active == "picks", tip: "Frames picked with P")
            if counts.unflagged < counts.all || active == "unflagged" {
                pill("unflagged", label: "Unflagged \(counts.unflagged)", active: active == "unflagged", tip: "Frames still to decide on")
            }
            if counts.rejected > 0 || active == "rejected" {
                pill("rejected", label: "Rejected \(counts.rejected)", active: active == "rejected", tip: "Frames rejected with X, left out of exports")
            }
        }
        .padding(.horizontal, Spacing.xs)
    }

    private func pill(_ filter: String, label: String, active: Bool, tip: String) -> some View {
        Button {
            store.setFilter(filter)
        } label: {
            Text(label)
                .appText(.controlLabel)
                .foregroundStyle(active ? EditorColor.foregroundPrimary : EditorColor.foregroundSecondary)
                .padding(.horizontal, Spacing.s + 2)
                .padding(.vertical, Spacing.xs)
                .background(
                    Capsule().fill(active ? EditorColor.selectedSegmentBackground : .clear)
                )
        }
        .buttonStyle(.plain)
        .help(tip)
    }
}

/// Thumbnail-size slider pill in the Roll View leading toolbar, matching
/// the Editor's zoom slider pill in geometry and coral-pink accent.
struct RollSizeSliderPill: View {
    @Bindable var store: EditorStore

    var body: some View {
        HStack(spacing: Spacing.xs) {
            Button {
                store.setThumbSize(store.thumbSize - 28)
            } label: {
                Image(systemName: "minus")
                    .appText(.zoomStepSymbol)
            }
            .buttonStyle(.plain)

            Slider(
                value: Binding(
                    get: { store.thumbSize },
                    set: { store.setThumbSize($0) }
                ),
                in: 110...340
            )
            .controlSize(.small)
            .tint(EditorColor.accent)
            .frame(width: EditorMetrics.zoomSliderWidth)

            Button {
                store.setThumbSize(store.thumbSize + 28)
            } label: {
                Image(systemName: "plus")
                    .appText(.zoomStepSymbol)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, Spacing.s)
        .padding(.vertical, Spacing.s)
        .background {
            Capsule(style: .continuous).fill(EditorColor.controlSurface)
        }
        .overlay {
            Capsule(style: .continuous)
                .strokeBorder(EditorColor.controlHairline, lineWidth: EditorMetrics.hairlineWidth)
        }
        .help("Thumbnail Size (+ / −)")
    }
}

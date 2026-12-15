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
        HStack(spacing: Spacing.m) {
            Button {
                store.stepRollZoom(zoomIn: false)
            } label: {
                Label("Smaller thumbnails", systemImage: "minus")
                    .labelStyle(.iconOnly)
                    .appText(.zoomStepSymbol)
                    .opacity(0.5)
            }
            .buttonStyle(.plain)

            Slider(value: rollZoomBinding,
                   in: Double(store.minRollColumnCount)...Double(store.maxRollColumnCount),
                   step: 1)
            .controlSize(.small)
            .tint(EditorColor.accent)
            .frame(width: EditorMetrics.zoomSliderWidth)
            .accessibilityLabel("Thumbnail size")
            .accessibilityValue("\(store.rollColumnCount) per row")

            Button {
                store.stepRollZoom(zoomIn: true)
            } label: {
                Label("Larger thumbnails", systemImage: "plus")
                    .labelStyle(.iconOnly)
                    .appText(.zoomStepSymbol)
                    .opacity(0.5)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, Spacing.s)
        .frame(height: EditorMetrics.toolbarPillHeight)
        .glassEffect(.regular, in: .capsule)
        .padding(.leading, Spacing.m)
        .help("Thumbnail Size (⌘+ / ⌘−)")
    }

    /// Slider moves in rows: right = zoom in (fewer per row), so the
    /// column count is inverted within its own range, one stop per row.
    private var rollZoomBinding: Binding<Double> {
        let lo = store.minRollColumnCount, hi = store.maxRollColumnCount
        return Binding(
            get: { Double(lo + hi - store.rollColumnCount) },
            set: { store.setRollColumns(lo + hi - Int($0.rounded())) }
        )
    }
}

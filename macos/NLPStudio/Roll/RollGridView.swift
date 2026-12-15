import SwiftUI

/// Shared grid geometry so the thumbnail-size limit agrees with the column
/// count calculation.
enum RollGridMetrics {
    static let tileSpacing: CGFloat = Spacing.l
    static let gridPadding: CGFloat = Spacing.l + Spacing.xs
    /// The largest zoom (biggest thumbnails) shows three frames per row.
    static let maxZoomColumns = 3
    /// The smallest zoom (smallest thumbnails) shows at most nine per row.
    static let maxColumnsPerRow = 9
}

/// Full-bleed roll workspace: the dismissible exposure-variance banner,
/// the thumbnail grid, the floating Liquid Glass progress bar and the
/// Quick Look overlay, styled with the Pixelmator Pro-inspired chrome of
/// the editor.
struct RollGridView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var gridSize: CGSize = .zero

    /// LazyVGrid tile spacing: generous Apple Photos breathing room.
    private let tileSpacing = RollGridMetrics.tileSpacing
    private let gridPadding = RollGridMetrics.gridPadding

    private struct VisibleFrame: Identifiable {
        let index: Int
        let frame: WireFrameSummary
        var id: String { frame.id }
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            EditorColor.canvas.ignoresSafeArea()

            VStack(spacing: 0) {
                if let note = store.roll?.exposure_note {
                    exposureBanner(note)
                }
                content
            }

            RollBottomBarView(store: store)
                .padding(Spacing.m)
        }
        .overlay {
            if store.quickLookIndex != nil {
                RollQuickLookOverlay(store: store)
                    .transition(.opacity)
            }
        }
        .animation(reduceMotion ? nil : EditorAnimation.panelSpring, value: store.quickLookIndex)
        .accessibilityIdentifier("roll-grid")
    }

    // MARK: - States

    @ViewBuilder
    private var content: some View {
        if frames.isEmpty {
            emptyRoll
        } else if shown.isEmpty {
            emptyFilter
        } else {
            grid
        }
    }

    private var emptyRoll: some View {
        ContentUnavailableView {
            Label("No Scans in Roll", systemImage: "film.stack")
        } description: {
            Text("Drop scans here or open another folder.")
        } actions: {
            Button("Open Folder…") { store.openPanel() }
                .buttonStyle(.glass)
                .controlSize(.large)
                .accessibilityIdentifier("roll-open-folder")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var emptyFilter: some View {
        ContentUnavailableView {
            Label(filterEmptyTitle, systemImage: filterEmptySymbol)
        } description: {
            Text(filterEmptyMessage)
        } actions: {
            Button("Show All Frames") { store.setFilter("all") }
                .buttonStyle(.glass)
                .controlSize(.large)
                .accessibilityIdentifier("roll-show-all-frames")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var filterEmptyTitle: String {
        switch store.roll?.filter {
        case "picks": return "No Picks Yet"
        case "rejected": return "No Rejected Frames"
        default: return "Every Frame Is Flagged"
        }
    }

    private var filterEmptySymbol: String {
        switch store.roll?.filter {
        case "picks": return "flag"
        case "rejected": return "xmark.circle"
        default: return "flag.slash"
        }
    }

    private var filterEmptyMessage: String {
        switch store.roll?.filter {
        case "picks": return "Pick frames with P to collect them here."
        case "rejected": return "Reject frames with X to review them here."
        default: return "Unflag a frame with U to bring it back into view."
        }
    }

    // MARK: - Grid

    private var grid: some View {
        let cols = columnCount(for: gridSize.width)
        let allFrames = frames
        let visibleItems = visibleFrames(allFrames)
        let selected = store.rollSelectedSet
        let activeIndex = store.roll?.active
        let filter = store.roll?.filter ?? "all"
        let gridColumns = GridColumnCache.columns(count: cols, spacing: tileSpacing)

        return ScrollViewReader { proxy in
            ScrollView(.vertical) {
                LazyVGrid(columns: gridColumns, spacing: tileSpacing) {
                    ForEach(visibleItems) { item in
                        RollFrameTileView(
                            store: store,
                            index: item.index,
                            frame: item.frame,
                            isSelected: selected.contains(item.index),
                            isActive: activeIndex == item.index,
                            rollFrameCount: allFrames.count,
                            filter: filter
                        )
                    }
                }
                .padding(gridPadding)
                .padding(.bottom, EditorMetrics.pillButtonHeight + Spacing.xl * 2)
                .frame(maxWidth: .infinity, minHeight: gridSize.height, alignment: .top)
                .contentShape(Rectangle())
                .onTapGesture { store.clearSelection() }
            }
            .scrollIndicators(.hidden)
            .onGeometryChange(for: CGSize.self) { $0.size } action: { size in
                gridSize = size
                store.setRollGridWidth(size.width)
            }
            .onAppear {
                store.gridColumns = cols
                store.setRollGridWidth(gridSize.width)
                scrollToActive(proxy: proxy, animated: false)
            }
            .onChange(of: cols) { _, newValue in
                store.gridColumns = newValue
            }
            .onChange(of: store.roll?.active) { _, _ in
                guard store.quickLookIndex == nil else { return }
                scrollToActive(proxy: proxy, animated: true)
            }
        }
    }

    private func visibleFrames(_ allFrames: [WireFrameSummary]) -> [VisibleFrame] {
        shown.compactMap { index in
            guard allFrames.indices.contains(index) else { return nil }
            return VisibleFrame(index: index, frame: allFrames[index])
        }
    }

    private func columnCount(for width: CGFloat) -> Int {
        guard width > 0 else { return 1 }
        let usable = width - gridPadding * 2 + tileSpacing
        return max(1, Int(floor(usable / (store.thumbSize + tileSpacing))))
    }

    private func scrollToActive(proxy: ScrollViewProxy, animated: Bool) {
        let allFrames = frames
        guard let active = store.roll?.active,
              allFrames.indices.contains(active),
              shown.contains(active) else { return }
        let target = allFrames[active].id
        let scroll = { proxy.scrollTo(target, anchor: .center) }
        if animated && !reduceMotion {
            withAnimation(EditorAnimation.panelSpring, scroll)
        } else {
            scroll()
        }
    }

    // MARK: - Exposure variance banner

    private func exposureBanner(_ spread: Double) -> some View {
        HStack(spacing: Spacing.s) {
            Image(systemName: "exclamationmark.triangle.fill")
                .appText(.cardSymbol)
                .foregroundStyle(EditorColor.statusWarn)
                .accessibilityHidden(true)

            Text(
                "Exposures vary by \(spread, format: .number.precision(.fractionLength(1))) EV — roll balanced by image content"
            )
            .appText(.caption)
            .foregroundStyle(EditorColor.foregroundSecondary)
            .lineLimit(2)
            .layoutPriority(1)

            Spacer(minLength: Spacing.s)

            Button("Use Exposure Data") { store.reconvertRollWithExposureData() }
                .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                .accessibilityIdentifier("roll-use-exposure-data")

            Button {
                store.dismissExposureNote()
            } label: {
                Image(systemName: "xmark")
                    .appText(.micro)
                    .foregroundStyle(EditorColor.foregroundTertiary)
                    .frame(width: EditorMetrics.cardIconButtonDiameter, height: EditorMetrics.cardIconButtonDiameter)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss exposure note")
            .accessibilityIdentifier("roll-dismiss-exposure-note")
        }
        .padding(.horizontal, Spacing.l)
        .padding(.vertical, Spacing.s)
        .background(EditorColor.cardBackground)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(EditorColor.cardHairline)
                .frame(height: EditorMetrics.hairlineWidth)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("roll-exposure-banner")
    }

    // MARK: - Data

    private var frames: [WireFrameSummary] { store.roll?.frames ?? [] }
    private var shown: [Int] { store.roll?.shown ?? [] }
}

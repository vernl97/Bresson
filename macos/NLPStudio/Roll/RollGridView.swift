import SwiftUI

/// Full-bleed roll workspace: the dismissible exposure-variance banner,
/// the thumbnail grid, the floating Liquid Glass progress bar and the
/// Quick Look overlay. Mirrors the egui roll grid while keeping the
/// Pixelmator Pro-inspired chrome of the editor.
struct RollGridView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// LazyVGrid tile spacing: generous Apple Photos breathing room.
    private let tileSpacing: CGFloat = Spacing.l
    private let gridPadding: CGFloat = Spacing.l + Spacing.xs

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
        .animation(EditorAnimation.panelSpring, value: store.quickLookIndex)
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
        GeometryReader { geo in
            let cols = columnCount(for: geo.size.width)
            let allFrames = frames
            let visibleIndices = shown.filter(allFrames.indices.contains)
            let selected = store.rollSelectedSet
            let activeIndex = store.roll?.active
            let filter = store.roll?.filter ?? "all"
            let gridColumns = GridColumnCache.columns(count: cols, spacing: tileSpacing)

            ScrollViewReader { proxy in
                ScrollView(.vertical) {
                    LazyVGrid(columns: gridColumns, spacing: tileSpacing) {
                        ForEach(visibleIndices, id: \.self) { index in
                            RollFrameTileView(
                                store: store,
                                index: index,
                                frame: allFrames[index],
                                isSelected: selected.contains(index),
                                isActive: activeIndex == index,
                                rollFrameCount: allFrames.count,
                                filter: filter
                            )
                        }
                    }
                    .padding(gridPadding)
                    .padding(.bottom, EditorMetrics.pillButtonHeight + Spacing.xl * 2)
                    .frame(maxWidth: .infinity, minHeight: geo.size.height, alignment: .top)
                    .contentShape(Rectangle())
                    .onTapGesture { store.clearSelection() }
                }
                .scrollIndicators(.hidden)
                .onAppear {
                    store.gridColumns = cols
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
    }

    private func columnCount(for width: CGFloat) -> Int {
        let usable = width - gridPadding * 2 + tileSpacing
        return max(1, Int(floor(usable / (store.thumbSize + tileSpacing))))
    }

    private func scrollToActive(proxy: ScrollViewProxy, animated: Bool) {
        guard let active = store.roll?.active, shown.contains(active) else { return }
        let scroll = { proxy.scrollTo(active, anchor: .center) }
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

/// Cache `GridItem` arrays keyed by column count/spacing so the grid does not
/// rebuild an identical array on every body evaluation.
@MainActor
private enum GridColumnCache {
    private struct Key: Hashable {
        let count: Int
        let spacing: CGFloat
    }

    private static var cache: [Key: [GridItem]] = [:]

    static func columns(count: Int, spacing: CGFloat) -> [GridItem] {
        let key = Key(count: count, spacing: spacing)
        if let cached = cache[key] { return cached }
        let items = Array(
            repeating: GridItem(.flexible(), spacing: spacing),
            count: count
        )
        cache[key] = items
        return items
    }
}

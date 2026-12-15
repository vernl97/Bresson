import SwiftUI

/// Floating macOS 26 Liquid Glass left sidebar showing the active roll's
/// frames, matching the right-side Inspector panel's surface, corner
/// radius, and padding. Auto-scrolls to keep the active frame centered.
struct FilmstripView: View {
    @Bindable var store: EditorStore

    var body: some View {
        let frames = self.frames
        VStack(spacing: 0) {
            header(count: frames.count)

            ScrollViewReader { proxy in
                ScrollView(.vertical) {
                    LazyVStack(spacing: Spacing.m) {
                        ForEach(frames.indices, id: \.self) { index in
                            cell(index: index, frame: frames[index])
                        }
                    }
                    .padding(.horizontal, Spacing.m)
                    .padding(.top, Spacing.xs)
                    .padding(.bottom, Spacing.m)
                }
                .scrollIndicators(.hidden)
                .onAppear { scrollToActive(proxy: proxy, animated: false, frames: frames) }
                .onChange(of: store.activeIndex) { _, _ in
                    scrollToActive(proxy: proxy, animated: true, frames: frames)
                }
            }
        }
        .frame(width: EditorMetrics.filmstripWidth)
        .frame(maxHeight: .infinity)
        .inspectorPanel()
        .accessibilityIdentifier("editor-filmstrip-sidebar")
    }

    // MARK: - Header

    private func header(count: Int) -> some View {
        HStack(spacing: Spacing.xs) {
            Text("Roll")
                .appText(.panelTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)

            Spacer(minLength: Spacing.xs)

            Text("\(count)")
                .appText(.hudBadge)
                .foregroundStyle(EditorColor.foregroundTertiary)
        }
        .padding(.horizontal, Spacing.m)
        .padding(.top, Spacing.m)
        .padding(.bottom, Spacing.s)
    }

    private var frames: [WireFrameSummary] {
        store.roll?.frames ?? []
    }

    // MARK: - Frame cell

    @ViewBuilder
    private func cell(index: Int, frame: WireFrameSummary) -> some View {
        let isSelected = index == store.activeIndex
        Button {
            withAnimation(EditorAnimation.controlSpring) { store.selectFrame(index) }
        } label: {
            VStack(spacing: Spacing.xs) {
                FilmstripThumbnailView(
                    store: store,
                    thumbId: frame.thumb_id,
                    isSelected: isSelected,
                    isDimmed: frame.flag == .reject
                )

                HStack(spacing: Spacing.xs) {
                    Text(String(format: "%02d", index + 1))
                        .appText(.hudBadge)
                        .foregroundStyle(
                            isSelected
                                ? EditorColor.foregroundPrimary
                                : EditorColor.foregroundTertiary
                        )

                    flagIcon(frame)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(frame.name)
        .accessibilityIdentifier("filmstrip-frame-\(index)")
    }

    @ViewBuilder
    private func flagIcon(_ frame: WireFrameSummary) -> some View {
        switch frame.flag {
        case .pick:
            Image(systemName: "flag.fill")
                .appText(.micro)
                .foregroundStyle(EditorColor.statusPick)
                .accessibilityHidden(true)
        case .reject:
            Image(systemName: "xmark.circle.fill")
                .appText(.micro)
                .foregroundStyle(EditorColor.statusReject)
                .accessibilityHidden(true)
        case .none:
            EmptyView()
        }
    }

    private func scrollToActive(proxy: ScrollViewProxy, animated: Bool, frames: [WireFrameSummary]) {
        guard let activeIndex = store.activeIndex, frames.indices.contains(activeIndex) else { return }
        let scroll = { proxy.scrollTo(activeIndex, anchor: .center) }
        if animated {
            withAnimation(EditorAnimation.panelSpring, scroll)
        } else {
            scroll()
        }
    }
}

/// Leaf view owning the thumbnail dictionary lookup so thumbnail churn only
/// re-evaluates the image surface, not the filmstrip or its cells.
private struct FilmstripThumbnailView: View {
    let store: EditorStore
    let thumbId: UInt64?
    let isSelected: Bool
    let isDimmed: Bool

    var body: some View {
        ZStack {
            if let thumbId, let nsImage = store.thumbnailImage(thumbId) {
                Image(nsImage: nsImage)
                    .resizable()
                    .scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: Radius.m, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
                            .strokeBorder(Color.white.opacity(0.27), lineWidth: 0.75)
                    }
                    .shadow(color: Color.black.opacity(0.40), radius: 6, y: 2)
                    .overlay {
                        if isSelected {
                            RoundedRectangle(cornerRadius: Radius.m + 2.5, style: .continuous)
                                .strokeBorder(EditorColor.accent, lineWidth: 2.5)
                                .padding(-3.5)
                        }
                    }
            } else {
                RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
                    .fill(EditorColor.cardBackground)
                    .aspectRatio(3 / 2, contentMode: .fit)
                    .overlay {
                        Image(systemName: "film")
                            .appText(.panelSymbol)
                            .foregroundStyle(EditorColor.foregroundTertiary)
                    }
                    .overlay {
                        if isSelected {
                            RoundedRectangle(cornerRadius: Radius.m + 2.5, style: .continuous)
                                .strokeBorder(EditorColor.accent, lineWidth: 2.5)
                                .padding(-3.5)
                        }
                    }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(maxHeight: 112)
        .padding(3.5)
        .opacity(isDimmed ? 0.45 : 1)
        .accessibilityHidden(true)
        .task(id: thumbId) {
            if let id = thumbId { store.requestThumbnail(id) }
        }
    }
}

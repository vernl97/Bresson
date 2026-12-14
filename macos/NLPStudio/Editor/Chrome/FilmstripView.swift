import SwiftUI

/// Floating macOS 26 Liquid Glass left sidebar showing the active roll's
/// frames, matching the right-side Inspector panel's surface, corner
/// radius, and padding. Auto-scrolls to keep the active frame centered.
struct FilmstripView: View {
    @Bindable var store: EditorStore

    var body: some View {
        VStack(spacing: 0) {
            header

            ScrollViewReader { proxy in
                ScrollView(.vertical) {
                    LazyVStack(spacing: Spacing.m) {
                        ForEach(Array(frames.enumerated()), id: \.offset) { index, frame in
                            cell(index: index, frame: frame)
                                .id(index)
                        }
                    }
                    .padding(.horizontal, Spacing.m)
                    .padding(.top, Spacing.xs)
                    .padding(.bottom, Spacing.m)
                }
                .scrollIndicators(.hidden)
                .onAppear { scrollToActive(proxy: proxy, animated: false) }
                .onChange(of: store.activeIndex) { _, _ in
                    scrollToActive(proxy: proxy, animated: true)
                }
            }
        }
        .frame(width: EditorMetrics.filmstripWidth)
        .frame(maxHeight: .infinity)
        .inspectorPanel()
        .accessibilityIdentifier("editor-filmstrip-sidebar")
    }

    // MARK: - Header

    private var header: some View {
        HStack(spacing: Spacing.xs) {
            Text("Roll")
                .appText(.panelTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)

            Spacer(minLength: Spacing.xs)

            Text("\(frames.count)")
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
                thumbnail(frame, isSelected: isSelected)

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

    @ViewBuilder
    private func thumbnail(_ frame: WireFrameSummary, isSelected: Bool) -> some View {
        ZStack {
            if let thumbId = frame.thumb_id, let nsImage = store.thumbImages[thumbId] {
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
        .opacity(frame.flag == .reject ? 0.45 : 1)
        .accessibilityHidden(true)
    }

    private func scrollToActive(proxy: ScrollViewProxy, animated: Bool) {
        guard let activeIndex = store.activeIndex, frames.indices.contains(activeIndex) else { return }
        let scroll = { proxy.scrollTo(activeIndex, anchor: .center) }
        if animated {
            withAnimation(EditorAnimation.panelSpring, scroll)
        } else {
            scroll()
        }
    }
}

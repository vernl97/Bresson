import SwiftUI

/// Horizontal filmstrip for the active roll, mirroring the prototype strip:
/// index + pick/reject mark over a thumbnail, coral-pink border on the
/// active frame, auto-scrolling to keep it in view.
struct FilmstripView: View {
    @Bindable var store: EditorStore

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                LazyHStack(spacing: Spacing.s) {
                    ForEach(Array(frames.enumerated()), id: \.offset) { index, frame in
                        cell(index: index, frame: frame)
                            .id(index)
                    }
                }
                .padding(.horizontal, Spacing.m)
                .padding(.vertical, Spacing.s)
            }
            .scrollIndicators(.hidden)
            .frame(height: EditorMetrics.controlHeight * 3 + Spacing.s)
            .background(EditorColor.toolbarBackground)
            .overlay(alignment: .top) {
                Rectangle()
                    .fill(EditorColor.cardHairline)
                    .frame(height: EditorMetrics.hairlineWidth)
            }
            .onAppear { scrollToActive(proxy: proxy, animated: false) }
            .onChange(of: store.activeIndex) { _, _ in
                scrollToActive(proxy: proxy, animated: true)
            }
        }
    }

    private var frames: [WireFrameSummary] {
        store.roll?.frames ?? []
    }

    @ViewBuilder
    private func cell(index: Int, frame: WireFrameSummary) -> some View {
        let isSelected = index == store.activeIndex
        Button {
            withAnimation(EditorAnimation.controlSpring) { store.selectFrame(index) }
        } label: {
            VStack(alignment: .leading, spacing: Spacing.xxs) {
                HStack(spacing: Spacing.xs) {
                    Text(String(format: "%02d", index + 1))
                        .appText(.micro)
                        .foregroundStyle(isSelected ? EditorColor.foregroundPrimary : EditorColor.foregroundTertiary)

                    Spacer(minLength: Spacing.s)

                    flagIcon(frame)
                }

                thumbnail(frame)
            }
            .padding(Spacing.xs)
            .background {
                RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
                    .fill(isSelected ? EditorColor.controlSurface : EditorColor.cardBackground)
            }
            .overlay {
                RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
                    .strokeBorder(
                        isSelected ? EditorColor.accent : EditorColor.cardHairline,
                        lineWidth: isSelected ? EditorMetrics.hairlineWidth * 2 : EditorMetrics.hairlineWidth
                    )
            }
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
            Image(systemName: "xmark")
                .appText(.micro)
                .foregroundStyle(EditorColor.statusReject)
                .accessibilityHidden(true)
        case .none:
            EmptyView()
        }
    }

    @ViewBuilder
    private func thumbnail(_ frame: WireFrameSummary) -> some View {
        Group {
            if let thumbId = frame.thumb_id, let nsImage = store.thumbImages[thumbId] {
                Image(nsImage: nsImage)
                    .resizable()
                    .scaledToFill()
            } else {
                ZStack {
                    EditorColor.cardBackground

                    Image(systemName: "film")
                        .appText(.panelSymbol)
                        .foregroundStyle(EditorColor.foregroundTertiary)
                }
            }
        }
        .frame(width: EditorMetrics.controlHeight * 3, height: EditorMetrics.controlHeight * 2)
        .clipShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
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

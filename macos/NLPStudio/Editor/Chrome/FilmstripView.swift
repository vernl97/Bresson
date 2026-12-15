import SwiftUI

/// Floating macOS 26 Liquid Glass left sidebar showing the active roll's
/// frames, matching the right-side Inspector panel's surface, corner
/// radius, and padding. Auto-scrolls to keep the active frame centered.
struct FilmstripView: View {
    @Bindable var store: EditorStore

    var body: some View {
        let frames = self.frames
        VStack(spacing: 0) {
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

    private var frames: [WireFrameSummary] {
        store.roll?.frames ?? []
    }

    // MARK: - Frame cell

    @ViewBuilder
    private func cell(index: Int, frame: WireFrameSummary) -> some View {
        let isSelected = index == store.activeIndex
        FilmstripThumbnailView(
            store: store,
            thumbId: frame.thumb_id,
            flag: frame.flag,
            isSelected: isSelected,
            isDimmed: frame.flag == .reject,
            onToggleFlag: { flag in
                store.flagFrames([index], flag: frame.flag == flag ? .none : flag)
            }
        )
        .contentShape(Rectangle())
        .onTapGesture {
            withAnimation(EditorAnimation.controlSpring) { store.selectFrame(index) }
        }
        .accessibilityLabel(frame.name)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("filmstrip-frame-\(index)")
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
    let flag: WireFlag
    let isSelected: Bool
    let isDimmed: Bool
    let onToggleFlag: (WireFlag) -> Void

    @State private var isHovered = false

    private let flagSlot: CGFloat = 20

    var body: some View {
        ZStack {
            if let thumbId, let nsImage = store.thumbnailImage(thumbId) {
                Image(nsImage: nsImage)
                    .resizable()
                    .scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                            .strokeBorder(Color.white.opacity(0.27), lineWidth: 0.75)
                    }
                    .overlay(alignment: .topTrailing) {
                        if isHovered || flag != .none {
                            flagBadge
                                .padding(Spacing.xs + 2)
                                .transition(.opacity.combined(with: .scale(scale: 0.92)))
                        }
                    }
                    .overlay {
                        if isSelected {
                            RoundedRectangle(cornerRadius: Radius.s + 2.5, style: .continuous)
                                .strokeBorder(EditorColor.accent, lineWidth: 2.5)
                                .padding(-3.5)
                        }
                    }
            } else {
                RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                    .fill(EditorColor.cardBackground)
                    .aspectRatio(3 / 2, contentMode: .fit)
                    .overlay {
                        Image(systemName: "film")
                            .appText(.panelSymbol)
                            .foregroundStyle(EditorColor.foregroundTertiary)
                    }
                    .overlay(alignment: .topTrailing) {
                        if isHovered || flag != .none {
                            flagBadge
                                .padding(Spacing.xs + 2)
                                .transition(.opacity.combined(with: .scale(scale: 0.92)))
                        }
                    }
                    .overlay {
                        if isSelected {
                            RoundedRectangle(cornerRadius: Radius.s + 2.5, style: .continuous)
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
        .onHover { isHovered = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovered)
        .animation(EditorAnimation.controlSpring, value: flag)
        .accessibilityHidden(true)
        .task(id: thumbId) {
            if let id = thumbId { store.requestThumbnail(id) }
        }
    }

    // MARK: - Floating Flag Badge

    private var flagBadge: some View {
        HStack(spacing: Spacing.xxs) {
            if isHovered || flag == .pick {
                flagButton(.pick)
            }
            if isHovered || flag == .reject {
                flagButton(.reject)
            }
        }
        .padding(.horizontal, Spacing.xs)
        .padding(.vertical, Spacing.xxs)
        .background(
            Capsule()
                .fill(Color.black.opacity(0.62))
                .overlay(Capsule().strokeBorder(Color.white.opacity(0.14), lineWidth: 0.5))
        )
    }

    @ViewBuilder
    private func flagButton(_ flag: WireFlag) -> some View {
        let isOn = self.flag == flag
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

        Button { onToggleFlag(flag) } label: {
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
}

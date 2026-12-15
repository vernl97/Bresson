import SwiftUI

/// Document tab strip under the window toolbar: one chip per photo opened
/// together, the editor's photo highlighted, no "add" button (tabs come
/// only from opening files). Long names scroll; the strip spans the window
/// above the canvas.
struct DocumentTabsView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: Spacing.xxs) {
                ForEach(store.documentTabs) { tab in
                    DocumentTabChip(
                        tab: tab,
                        isActive: store.activeDocumentPath == tab.path
                    ) {
                        withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) {
                            store.selectDocumentTab(tab)
                        }
                    }
                    .accessibilityIdentifier("document-tab-\(tab.name)")
                }
            }
            .padding(.horizontal, Spacing.s)
            .padding(.vertical, Spacing.xs)
        }
        .scrollIndicators(.hidden)
        // Same Liquid Glass as the floating side panels, square cornered
        // because the strip runs edge to edge under the toolbar.
        .glassEffect(.regular, in: .rect(cornerRadius: 0))
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(EditorColor.cardHairline)
                .frame(height: EditorMetrics.hairlineWidth)
        }
        .accessibilityIdentifier("document-tabs")
    }
}

private struct DocumentTabChip: View {
    let tab: EditorDocumentTab
    let isActive: Bool
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Text(tab.name)
                .appText(.caption)
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(isActive ? EditorColor.foregroundPrimary : EditorColor.foregroundSecondary)
                .padding(.horizontal, Spacing.m)
                .frame(height: EditorMetrics.documentTabHeight)
                .background {
                    RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                        .fill(fill)
                }
                .contentShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
        }
        .buttonStyle(.plain)
        .help(tab.path)
        .onHover { isHovered = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovered)
        .accessibilityLabel(tab.name)
        .accessibilityAddTraits(isActive ? .isSelected : [])
    }

    private var fill: Color {
        if isActive { return EditorColor.controlSurfaceHover }
        return isHovered ? EditorColor.controlSurface : EditorColor.cardBackground
    }
}

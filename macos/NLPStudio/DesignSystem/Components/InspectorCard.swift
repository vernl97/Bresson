import SwiftUI

struct InspectorCard<Content: View>: View {
    let title: String
    var isModified: Bool = false
    var onReset: (() -> Void)?
    var toggleBinding: Binding<Bool>?
    var isCollapsedBinding: Binding<Bool>?
    var showsCollapseDisclosure: Bool = false
    var accessibilityIdentifier: String?
    var horizontalPadding: CGFloat = Spacing.m
    var verticalPadding: CGFloat = Spacing.m

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var internalCollapsed = false
    private let content: Content

    init(
        title: String,
        isModified: Bool = false,
        onReset: (() -> Void)? = nil,
        toggleBinding: Binding<Bool>? = nil,
        isCollapsed: Binding<Bool>? = nil,
        showsCollapseDisclosure: Bool = false,
        startsCollapsed: Bool = false,
        accessibilityIdentifier: String? = nil,
        horizontalPadding: CGFloat = Spacing.m,
        verticalPadding: CGFloat = Spacing.m,
        @ViewBuilder content: () -> Content
    ) {
        self.title = title
        self.isModified = isModified
        self.onReset = onReset
        self.toggleBinding = toggleBinding
        isCollapsedBinding = isCollapsed
        self.showsCollapseDisclosure = showsCollapseDisclosure
        self.accessibilityIdentifier = accessibilityIdentifier
        self.horizontalPadding = horizontalPadding
        self.verticalPadding = verticalPadding
        _internalCollapsed = State(initialValue: startsCollapsed)
        self.content = content()
    }

    private var effectiveCollapsed: Binding<Bool> {
        isCollapsedBinding ?? $internalCollapsed
    }

    private var isBodyVisible: Bool {
        if let toggleBinding {
            return toggleBinding.wrappedValue && !effectiveCollapsed.wrappedValue
        }
        return !effectiveCollapsed.wrappedValue
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            header
            if isBodyVisible {
                content
                    .transition(.opacity)
            }
        }
        .padding(.horizontal, horizontalPadding)
        .padding(.vertical, verticalPadding)
        .background {
            RoundedRectangle(cornerRadius: Radius.card, style: .continuous)
                .fill(EditorColor.cardBackground)
        }
        .overlay {
            RoundedRectangle(cornerRadius: Radius.card, style: .continuous)
                .strokeBorder(EditorColor.cardHairline, lineWidth: EditorMetrics.hairlineWidth)
                .allowsHitTesting(false)
        }
        .animation(reduceMotion ? nil : EditorAnimation.panelSpring, value: isBodyVisible)
        .accessibilityIdentifier(accessibilityIdentifier ?? "\(title)-card")
    }

    private var header: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            Text(title)
                .appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .lineLimit(1)

            Spacer(minLength: Spacing.s)

            if isModified, let onReset {
                Button("Reset \(title)", systemImage: "arrow.counterclockwise", action: onReset)
                    .labelStyle(.iconOnly)
                    .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.cardIconButtonDiameter))
                    .help("Reset \(title)")
            }

            if let toggleBinding {
                PixelmatorToggle(isOn: toggleBinding, accessibilityLabel: "Enable \(title)")
            }

            if isCollapsedBinding != nil || showsCollapseDisclosure {
                Button {
                    withAnimation(reduceMotion ? nil : EditorAnimation.panelSpring) {
                        effectiveCollapsed.wrappedValue.toggle()
                    }
                } label: {
                    Image(systemName: "chevron.right")
                        .appText(.micro)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                        .rotationEffect(.degrees(effectiveCollapsed.wrappedValue ? 0 : 90))
                }
                .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.cardIconButtonDiameter))
                .accessibilityLabel(effectiveCollapsed.wrappedValue ? "Expand" : "Collapse")
                .help(effectiveCollapsed.wrappedValue ? "Expand" : "Collapse")
            }
        }
        .frame(minHeight: EditorMetrics.cardHeaderHeight)
    }
}

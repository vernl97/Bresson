import SwiftUI

struct InspectorCard<Content: View>: View {
    let title: String
    var isModified: Bool = false
    var onReset: (() -> Void)?
    var toggleBinding: Binding<Bool>?
    var isCollapsedBinding: Binding<Bool>?
    var showsCollapseDisclosure: Bool = false
    var accessibilityIdentifier: String?

    @State private var internalCollapsed = false
    private let contentBuilder: () -> Content

    init(
        title: String,
        isModified: Bool = false,
        onReset: (() -> Void)? = nil,
        toggleBinding: Binding<Bool>? = nil,
        isCollapsed: Binding<Bool>? = nil,
        showsCollapseDisclosure: Bool = false,
        startsCollapsed: Bool = false,
        accessibilityIdentifier: String? = nil,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.title = title
        self.isModified = isModified
        self.onReset = onReset
        self.toggleBinding = toggleBinding
        isCollapsedBinding = isCollapsed
        self.showsCollapseDisclosure = showsCollapseDisclosure
        self.accessibilityIdentifier = accessibilityIdentifier
        _internalCollapsed = State(initialValue: startsCollapsed)
        contentBuilder = content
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
                contentBuilder()
                    .transition(.opacity)
            }
        }
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, Spacing.m)
        .background {
            RoundedRectangle(cornerRadius: Radius.card, style: .continuous)
                .fill(EditorColor.cardBackground)
        }
        .overlay {
            RoundedRectangle(cornerRadius: Radius.card, style: .continuous)
                .strokeBorder(EditorColor.cardHairline, lineWidth: EditorMetrics.hairlineWidth)
                .allowsHitTesting(false)
        }
        .animation(EditorAnimation.panelSpring, value: isBodyVisible)
        .accessibilityIdentifier(accessibilityIdentifier ?? "\(title)-card")
    }

    private var header: some View {
        HStack(spacing: Spacing.s) {
            Text(title)
                .appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .lineLimit(1)

            Spacer(minLength: Spacing.s)

            if isModified, let onReset {
                Button(action: onReset) {
                    Image(systemName: "arrow.counterclockwise")
                        .appText(.cardSymbol)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                }
                .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.cardIconButtonDiameter))
                .help("Reset \(title)")
            }

            if let toggleBinding {
                PixelmatorToggle(isOn: toggleBinding)
            }

            if isCollapsedBinding != nil || showsCollapseDisclosure {
                Button {
                    withAnimation(EditorAnimation.panelSpring) {
                        effectiveCollapsed.wrappedValue.toggle()
                    }
                } label: {
                    Image(systemName: "chevron.right")
                        .appText(.micro)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                        .rotationEffect(.degrees(effectiveCollapsed.wrappedValue ? 0 : 90))
                }
                .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.cardIconButtonDiameter))
            }
        }
    }
}

import SwiftUI

/// Wide capsule action in the welcome screen's left column. Mirrors the
/// Pixelmator Pro start-window rows: leading symbol, then the label.
struct WelcomeActionButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        WelcomeActionButtonLabel(configuration: configuration)
    }
}

private struct WelcomeActionButtonLabel: View {
    let configuration: ButtonStyleConfiguration
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovering = false

    private var fill: Color {
        if configuration.isPressed { return EditorColor.selectedSegmentBackground }
        return isHovering ? EditorColor.selectedSegmentBackground.opacity(0.75) : EditorColor.cardBackground
    }

    var body: some View {
        configuration.label
            .appText(.welcomeAction)
            .foregroundStyle(EditorColor.foregroundPrimary)
            .padding(.horizontal, Spacing.l + Spacing.xxs)
            .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
            .background {
                Capsule(style: .continuous).fill(fill)
            }
            .overlay {
                Capsule(style: .continuous)
                    .strokeBorder(EditorColor.cardHairline, lineWidth: EditorMetrics.hairlineWidth)
            }
            .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
            .contentShape(Capsule(style: .continuous))
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}

/// Small circular close control in the card's top-left corner.
struct WelcomeCloseButton: View {
    let action: () -> Void
    @State private var isHovering = false

    var body: some View {
        Button(action: action) {
            Image(systemName: "xmark")
                .appText(.welcomeCloseSymbol)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .frame(width: 18, height: 18)
                .background {
                    Circle().fill(isHovering ? EditorColor.controlSurfaceHover : EditorColor.controlSurface)
                }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { isHovering = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovering)
        .help("Close Window")
        .accessibilityLabel("Close Window")
        .accessibilityIdentifier("welcome-close")
    }
}

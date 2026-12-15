import SwiftUI

/// Compact text button ("Stop") for the progress section.
struct RollBarTextButton: View {
    let title: String
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Text(title)
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .padding(.horizontal, Spacing.s)
                .frame(height: EditorMetrics.cardIconButtonDiameter)
                .background {
                    RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                        .fill(isHovered ? EditorColor.controlSurfaceHover : Color.clear)
                }
                .contentShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovered)
    }
}

import SwiftUI

/// A symbol button sized for the floating glass bars. Plain style with a
/// rounded hover fill, never a nested glass surface.
struct RollBarIconButton: View {
    let symbol: String
    var tint: Color = EditorColor.foregroundPrimary
    let help: String
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .appText(.panelSymbol)
                .foregroundStyle(tint)
                .frame(
                    width: EditorMetrics.compactToolButtonDiameter,
                    height: EditorMetrics.compactToolButtonDiameter
                )
                .background {
                    RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                        .fill(isHovered ? EditorColor.controlSurfaceHover : Color.clear)
                }
                .contentShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovered)
        .help(help)
        .accessibilityLabel(help)
    }
}

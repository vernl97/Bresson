import SwiftUI

/// One key drawn as a small native keycap badge.
struct KeycapBadge: View {
    let text: String

    var body: some View {
        Text(text)
            .appText(.micro)
            .foregroundStyle(EditorColor.foregroundPrimary)
            .lineLimit(1)
            .padding(.horizontal, Spacing.s)
            .padding(.vertical, Spacing.xxs)
            .frame(minWidth: 22)
            .background {
                RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                    .fill(EditorColor.controlSurface)
            }
            .overlay {
                RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                    .strokeBorder(
                        EditorColor.controlHairline, lineWidth: EditorMetrics.hairlineWidth)
            }
            .accessibilityLabel(text)
    }
}

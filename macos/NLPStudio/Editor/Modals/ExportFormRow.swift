import SwiftUI

/// Right-aligned label + full-width control row matching the export sheet.
struct ExportFormRow<Content: View>: View {
    let label: String
    let content: Content

    init(_ label: String, @ViewBuilder content: () -> Content) {
        self.label = label
        self.content = content()
    }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            Text(label)
                .appText(.controlLabel)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: 96, alignment: .trailing)
            content
        }
    }
}

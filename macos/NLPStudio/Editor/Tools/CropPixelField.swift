import SwiftUI

/// `W:`/`H:` pixel field: label outside the control surface, the value and
/// `px` right-aligned inside it, and bare up/down chevrons at the right edge.
struct CropPixelField: View {
    let title: String
    @Binding var value: Int
    let range: ClosedRange<Int>

    var body: some View {
        HStack(spacing: Spacing.xs) {
            Text("\(title):")
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)

            HStack(spacing: Spacing.xs) {
                Spacer(minLength: Spacing.xs)

                TextField("", value: $value, format: .number.grouping(.never))
                    .textFieldStyle(.plain)
                    .appText(.tabularValue)
                    .multilineTextAlignment(.trailing)
                    .frame(width: 50)
                    .accessibilityLabel(title == "W" ? "Width in pixels" : "Height in pixels")
                    .accessibilityIdentifier("crop-\(title.lowercased())-field")

                Text("px")
                    .appText(.caption)
                    .foregroundStyle(EditorColor.foregroundTertiary)
                    // Keep the unit on the value's line ("5001 px"): without
                    // this the narrow pill squeezes it into stacked letters.
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                    .layoutPriority(1)

                CropStepper(value: $value, range: range, fieldName: title == "W" ? "width" : "height")
            }
            .padding(.leading, Spacing.xs)
            .padding(.trailing, Spacing.xs)
            .frame(maxWidth: .infinity)
            .frame(height: EditorMetrics.pillButtonHeight)
            .background {
                RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
                    .fill(EditorColor.controlSurface)
            }
        }
        .frame(maxWidth: .infinity)
    }
}

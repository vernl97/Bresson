import SwiftUI

/// Format / Color Profile / Quality / Size / Sharpening rows for the export sheet.
struct ExportFormatSection: View {
    @Bindable var model: ExportDraft

    var body: some View {
        ExportFormRow("Format:") {
            PixelmatorPicker(selection: $model.draft.format, options: Self.formats, accessibilityLabel: "Format")
        }

        ExportFormRow("Color Profile:") {
            PixelmatorPicker(selection: $model.draft.space, options: Self.spaces, accessibilityLabel: "Color profile")
        }

        if model.draft.format == "Jpeg" {
            ExportFormRow("Quality:") {
                HStack(spacing: Spacing.s) {
                    Slider(value: $model.draft.jpegQualityValue, in: 1...100, step: 1)
                        .tint(EditorColor.accent)
                        .controlSize(.small)
                        .accessibilityLabel("JPEG quality")
                    Text("\(model.draft.jpeg_quality) %")
                        .appText(.tabularValue)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                        .frame(width: 48, height: 24)
                        .background(
                            RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                                .fill(EditorColor.controlSurface)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                                .strokeBorder(EditorColor.controlHairline, lineWidth: EditorMetrics.hairlineWidth)
                        )
                }
            }

            ExportFormRow("HDR:") {
                HStack(spacing: Spacing.s) {
                    PixelmatorToggle(isOn: $model.draft.hdr)
                        .accessibilityLabel("HDR gain map (ISO 21496-1)")
                    Text("Gain map (ISO 21496-1)")
                        .appText(.caption)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                        .accessibilityHidden(true)
                }
            }
        }

        if model.draft.format == "Tiff" {
            ExportFormRow("Options:") {
                HStack(spacing: Spacing.l) {
                    PixelmatorToggle("16-bit", isOn: $model.draft.sixteen_bit)
                    PixelmatorToggle("ZIP", isOn: $model.draft.zip_compression)
                }
            }
        }

        ExportFormRow("Size:") {
            PixelmatorPicker(selection: $model.draft.longEdgeValue, options: Self.longEdges, accessibilityLabel: "Export size")
        }

        ExportFormRow("Sharpening:") {
            PixelmatorPicker(selection: $model.draft.sharpening, options: Self.sharpenings, accessibilityLabel: "Sharpening")
        }
    }

    private static let formats: [(value: String, label: String)] = [("Jpeg", "JPEG"), ("Tiff", "TIFF")]
    private static let spaces: [(value: String, label: String)] = [
        ("Srgb", "sRGB"), ("AdobeRgb", "AdobeRGB"), ("ProPhoto", "ProPhoto RGB")
    ]
    private static let sharpenings: [(value: String, label: String)] = [
        ("LeaveAsSet", "Leave As Set"), ("Off", "Off"), ("Lab", "Lab"), ("Scanner", "Scanner")
    ]
    private static let longEdges: [(value: Int, label: String)] = [
        (0, "Original Size"), (2000, "2000 px"), (3000, "3000 px (Lab M)"), (4500, "4500 px"), (6000, "6000 px (Lab L)")
    ]
}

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

/// Bare stacked chevrons, without the bezel the stock stepper draws.
private struct CropStepper: View {
    @Binding var value: Int
    let range: ClosedRange<Int>
    let fieldName: String

    var body: some View {
        VStack(spacing: 0) {
            stepButton("chevron.up", delta: 1)
            stepButton("chevron.down", delta: -1)
        }
    }

    private func stepButton(_ symbol: String, delta: Int) -> some View {
        Button {
            value = min(max(value + delta, range.lowerBound), range.upperBound)
        } label: {
            Image(systemName: symbol)
                .appText(.zoomStepSymbol)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: 16, height: 12)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(delta > 0 ? "Increase \(fieldName)" : "Decrease \(fieldName)")
    }
}

/// Full-width rounded-rectangle button (Auto Crop, Auto Straighten, the
/// footer actions) — the reference's shape, not a capsule.
struct CropWideButtonStyle: ButtonStyle {
    var isProminent: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        CropWideButton(configuration: configuration, isProminent: isProminent)
    }
}

private struct CropWideButton: View {
    let configuration: ButtonStyleConfiguration
    let isProminent: Bool

    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovering = false

    private var fill: Color {
        if isProminent {
            if configuration.isPressed { return EditorColor.accentPressed }
            return isHovering ? EditorColor.accentHover : EditorColor.accent
        }
        if configuration.isPressed { return EditorColor.controlSurfacePressed }
        return isHovering ? EditorColor.controlSurfaceHover : EditorColor.controlSurface
    }

    var body: some View {
        configuration.label
            .appText(.controlLabel)
            .foregroundStyle(isProminent ? EditorColor.onAccent : EditorColor.foregroundPrimary)
            .frame(maxWidth: .infinity)
            .frame(height: EditorMetrics.pillButtonHeight)
            .background {
                RoundedRectangle(cornerRadius: Radius.control, style: .continuous).fill(fill)
            }
            .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
            .contentShape(RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}

/// Equal-width rounded button for the crop transform strip.
struct CropRowButtonStyle: ButtonStyle {
    var isActive: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        CropRowButton(configuration: configuration, isActive: isActive)
    }
}

private struct CropRowButton: View {
    let configuration: ButtonStyleConfiguration
    let isActive: Bool
    @State private var isHovering = false

    var body: some View {
        configuration.label
            .font(.system(size: EditorMetrics.toolbarIconSize, weight: .medium))
            .foregroundStyle(isActive ? EditorColor.activeToolForeground : EditorColor.foregroundPrimary)
            .frame(maxWidth: .infinity)
            .frame(height: EditorMetrics.pillButtonHeight)
            .background {
                RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
                    .fill(isActive ? EditorColor.activeToolBackground
                          : (isHovering ? EditorColor.controlSurfaceHover : EditorColor.controlSurface))
            }
            .contentShape(RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}

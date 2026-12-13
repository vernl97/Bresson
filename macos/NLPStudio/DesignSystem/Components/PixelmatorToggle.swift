import SwiftUI

/// Native macOS 26 stock switch toggle tinted with Pixelmator Pro's coral-pink accent.
struct PixelmatorToggle: View {
    @Binding var isOn: Bool
    var label: String?
    var accessibilityIdentifier: String?

    init(
        _ label: String? = nil,
        isOn: Binding<Bool>,
        accessibilityIdentifier: String? = nil
    ) {
        self.label = label
        _isOn = isOn
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    var body: some View {
        if let label {
            HStack(spacing: Spacing.s) {
                Text(label)
                    .appText(.controlLabel)
                    .foregroundStyle(EditorColor.foregroundSecondary)
                stockSwitch(accessibilityText: label)
            }
        } else {
            stockSwitch(accessibilityText: "Toggle")
        }
    }

    private func stockSwitch(accessibilityText: String) -> some View {
        Toggle(accessibilityText, isOn: $isOn)
            .toggleStyle(.switch)
            .labelsHidden()
            .controlSize(.small)
            .tint(EditorColor.accent)
            .accessibilityIdentifier(accessibilityIdentifier ?? "\(accessibilityText)-toggle")
    }
}

import SwiftUI

/// Tone card: Exposure (in stops), Brightness, Contrast, Highlights,
/// Shadows, Whites and Blacks — the Bresson exact ranges from the prototype.
struct BasicToneCardView: View {
    @Bindable var store: EditorStore

    var body: some View {
        InspectorCard(
            title: "Tone",
            isModified: store.sectionModified("tone"),
            onReset: { store.resetSection("tone") }
        ) {
            VStack(spacing: Spacing.xs) {
                slider(title: "Exposure", keyPath: \.print_exposure, in: -5...5, defaultValue: 0, step: 0.1, unit: " EV")
                slider(title: "Brightness", keyPath: \.brightness, in: -50...50, defaultValue: 0)
                slider(title: "Contrast", keyPath: \.contrast, in: -50...50, defaultValue: 0)
                slider(title: "Highlights", keyPath: \.highlights, in: -50...50, defaultValue: 0)
                slider(title: "Shadows", keyPath: \.shadows, in: -50...50, defaultValue: 0)
                slider(title: "Whites", keyPath: \.whites, in: -100...100, defaultValue: 0)
                slider(title: "Blacks", keyPath: \.blacks, in: -100...100, defaultValue: 0)
            }
        }
        .accessibilityIdentifier("tone-card")
    }

    private func slider(
        title: String,
        keyPath: WritableKeyPath<WireSettings, Float>,
        in range: ClosedRange<Double>,
        defaultValue: Double,
        step: Double = 1,
        unit: String? = nil
    ) -> some View {
        PrecisionSlider(
            title: title,
            value: binding(for: keyPath),
            in: range,
            defaultValue: defaultValue,
            step: step,
            unit: unit,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() }
        )
    }

    private func binding(for keyPath: WritableKeyPath<WireSettings, Float>) -> Binding<Double> {
        Binding(
            get: { Double(store.settings[keyPath: keyPath]) },
            set: { value in store.previewSettings { $0[keyPath: keyPath] = Float(value) } }
        )
    }
}

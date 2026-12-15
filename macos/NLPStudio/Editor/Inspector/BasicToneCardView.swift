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
                slider(title: "Exposure", value: $store.printExposure, in: -5...5, defaultValue: 0, step: 0.1, unit: " EV")
                slider(title: "Brightness", value: $store.brightness, in: -50...50, defaultValue: 0)
                slider(title: "Contrast", value: $store.contrast, in: -50...50, defaultValue: 0)
                slider(title: "Highlights", value: $store.highlights, in: -50...50, defaultValue: 0)
                slider(title: "Shadows", value: $store.shadows, in: -50...50, defaultValue: 0)
                slider(title: "Whites", value: $store.whites, in: -100...100, defaultValue: 0)
                slider(title: "Blacks", value: $store.blacks, in: -100...100, defaultValue: 0)
            }
        }
        .accessibilityIdentifier("tone-card")
    }

    private func slider(
        title: String,
        value: Binding<Double>,
        in range: ClosedRange<Double>,
        defaultValue: Double,
        step: Double = 1,
        unit: String? = nil
    ) -> some View {
        PrecisionSlider(
            title: title,
            value: value,
            in: range,
            defaultValue: defaultValue,
            step: step,
            unit: unit,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() }
        )
    }
}

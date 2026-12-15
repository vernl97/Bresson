import SwiftUI

/// Finishing (print character) card: Glow, Fade and Chroma Noise reduction.
struct FinishingCardView: View {
    @Bindable var store: EditorStore

    var body: some View {
        InspectorCard(
            title: "Finishing",
            isModified: store.sectionModified("print_character"),
            onReset: { store.resetSection("print_character") }
        ) {
            VStack(spacing: Spacing.xs) {
                slider(title: "Glow", value: $store.glow, in: -50...50, defaultValue: 0)
                slider(title: "Fade", value: $store.fade, in: -50...50, defaultValue: 0)
                slider(title: "Chroma Noise", value: $store.chromaDenoise, in: 0...100, defaultValue: 25)
            }
        }
        .accessibilityIdentifier("finishing-card")
    }

    private func slider(
        title: String,
        value: Binding<Double>,
        in range: ClosedRange<Double>,
        defaultValue: Double
    ) -> some View {
        PrecisionSlider(
            title: title,
            value: value,
            in: range,
            defaultValue: defaultValue,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() }
        )
    }
}

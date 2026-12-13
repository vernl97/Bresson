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
                slider(title: "Glow", keyPath: \.glow, in: -50...50, defaultValue: 0)
                slider(title: "Fade", keyPath: \.fade, in: -50...50, defaultValue: 0)
                slider(title: "Chroma Noise", keyPath: \.chroma_denoise, in: 0...100, defaultValue: 25)
            }
        }
        .accessibilityIdentifier("finishing-card")
    }

    private func slider(
        title: String,
        keyPath: WritableKeyPath<WireSettings, Float>,
        in range: ClosedRange<Double>,
        defaultValue: Double
    ) -> some View {
        PrecisionSlider(
            title: title,
            value: binding(for: keyPath),
            in: range,
            defaultValue: defaultValue,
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

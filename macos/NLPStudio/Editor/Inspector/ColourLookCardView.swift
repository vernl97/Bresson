import SwiftUI

/// Color Balance & Look card: three stacked 3-way color wheels (Highlights,
/// Midtones, Shadows, each with saturation and brightness arcs), then the
/// look (LUT) picker with Amount and post-saturation.
struct ColourLookCardView: View {
    @Bindable var store: EditorStore

    var body: some View {
        InspectorCard(
            title: "Color Balance & Look",
            isModified: store.sectionModified("colour"),
            onReset: { store.resetSection("colour") }
        ) {
            VStack(spacing: Spacing.m) {
                colorWheels

                Divider()
                    .overlay { EditorColor.cardHairline }
                    .padding(.vertical, Spacing.xxs)

                PixelmatorPicker(
                    selection: $store.lut,
                    options: store.presets.luts.map { (value: $0.value, label: $0.label) },
                    accessibilityLabel: "Look",
                    accessibilityIdentifier: "look-picker"
                )
                slider(title: "Amount", value: $store.lutStrength, in: 0...200, defaultValue: 100, unit: "%")
                saturationSlider
            }
        }
        .accessibilityIdentifier("colour-look-card")
    }

    private var colorWheels: some View {
        VStack(spacing: Spacing.s) {
            ForEach(ColorBalanceTone.allCases) { tone in
                VStack(spacing: Spacing.xs) {
                    ToneColorWheel(
                        tone: tone,
                        state: store.colorBalanceState(tone),
                        onChange: { store.previewColorBalance(tone, state: $0) },
                        onDragBegan: { store.beginEdit() },
                        onDragEnded: { store.commitCurrentSettings() },
                        onReset: { store.resetColorBalance(tone) }
                    )
                    switch tone {
                    case .highlights:
                        rangeSlider(
                            value: $store.highRange,
                            identifier: "highlights-range-slider"
                        )
                    case .midtones:
                        EmptyView()
                    case .shadows:
                        rangeSlider(
                            value: $store.shadowRange,
                            identifier: "shadows-range-slider"
                        )
                    }
                }
            }
        }
    }

    private var saturationSlider: some View {
        PrecisionSlider(
            title: "Saturation",
            value: $store.postSaturation,
            in: 1...10,
            defaultValue: 5,
            step: 1,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() },
            accessibilityIdentifier: "post-saturation-slider"
        )
    }

    private func rangeSlider(value: Binding<Double>, identifier: String) -> some View {
        PrecisionSlider(
            title: "Range",
            value: value,
            in: 1...10,
            defaultValue: 5,
            step: 1,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() },
            accessibilityIdentifier: identifier
        )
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

import SwiftUI

/// Color Balance & Look card: three-way CMY filtration (Midtones /
/// Highlights / Shadows, Range only outside the mids), then the look (LUT)
/// picker with Amount and post-saturation.
struct ColourLookCardView: View {
    @Bindable var store: EditorStore

    @State private var colourTab: ColorToneTab = .midtones

    private static let toneSegments: [(value: ColorToneTab, label: String)] =
        ColorToneTab.allCases.map { (value: $0, label: $0.rawValue) }

    var body: some View {
        InspectorCard(
            title: "Color Balance & Look",
            isModified: store.sectionModified("colour"),
            onReset: { store.resetSection("colour") }
        ) {
            VStack(spacing: Spacing.s) {
                PixelmatorSegmentedControl(
                    selection: $colourTab,
                    segments: Self.toneSegments,
                    accessibilityLabel: "Color Balance Tones",
                    accessibilityIdentifier: "colour-tone-tabs"
                )

                toneSliders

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

    @ViewBuilder
    private var toneSliders: some View {
        switch colourTab.rawValue {
        case "Highlights":
            cmySliders(cyan: $store.highCyan, magenta: $store.highTint, yellow: $store.highTemp)
            slider(title: "Range", value: $store.highRange, in: 1...10, defaultValue: 5)
        case "Shadows":
            cmySliders(cyan: $store.shadowCyan, magenta: $store.shadowTint, yellow: $store.shadowTemp)
            slider(title: "Range", value: $store.shadowRange, in: 1...10, defaultValue: 5)
        default:
            cmySliders(cyan: $store.midCyan, magenta: $store.midTint, yellow: $store.midTemp)
        }
    }

    private func cmySliders(
        cyan: Binding<Double>,
        magenta: Binding<Double>,
        yellow: Binding<Double>
    ) -> some View {
        VStack(spacing: Spacing.xs) {
            slider(title: "Cyan", value: cyan, in: -75...75, defaultValue: 0, trackGradient: EditorColor.redCyanGradient)
            slider(title: "Magenta", value: magenta, in: -75...75, defaultValue: 0, trackGradient: EditorColor.greenMagentaGradient)
            slider(title: "Yellow", value: yellow, in: -75...75, defaultValue: 0, trackGradient: EditorColor.blueYellowGradient)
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

    private func slider(
        title: String,
        value: Binding<Double>,
        in range: ClosedRange<Double>,
        defaultValue: Double,
        step: Double = 1,
        trackGradient: LinearGradient? = nil,
        unit: String? = nil
    ) -> some View {
        PrecisionSlider(
            title: title,
            value: value,
            in: range,
            defaultValue: defaultValue,
            step: step,
            trackGradient: trackGradient,
            unit: unit,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() }
        )
    }
}

import SwiftUI

/// Color Balance & Look card: a dropdown switches between the 3-way color
/// wheels and the legacy C/M/Y sliders for one tonal range, then the look
/// (LUT) picker with Amount and post-saturation.
struct ColourLookCardView: View {
    @Bindable var store: EditorStore

    private static let balanceSections: [PixelmatorMenuSection<ColorBalanceMode>] = [
        PixelmatorMenuSection(title: "Color Wheels", options: [
            (value: .master, label: ColorBalanceMode.master.title),
            (value: .threeWay, label: ColorBalanceMode.threeWay.title),
        ]),
        PixelmatorMenuSection(title: "Sliders", options: [
            (value: .shadows, label: ColorBalanceMode.shadows.title),
            (value: .midtones, label: ColorBalanceMode.midtones.title),
            (value: .highlights, label: ColorBalanceMode.highlights.title),
        ]),
    ]

    var body: some View {
        InspectorCard(
            title: "Color Balance & Look",
            isModified: store.sectionModified("colour"),
            onReset: { store.resetSection("colour") }
        ) {
            VStack(spacing: Spacing.m) {
                PixelmatorGroupedPicker(
                    selection: $store.colorBalanceMode,
                    sections: Self.balanceSections,
                    accessibilityLabel: "Color Balance Controls",
                    accessibilityIdentifier: "color-balance-mode-picker"
                )

                colorBalanceControl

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
    private var colorBalanceControl: some View {
        if let target = store.colorBalanceMode.sliderTarget {
            toneSliders(target)
        } else if let target = store.colorBalanceMode.singleWheelTarget {
            colorWheel(target)
        } else {
            VStack(spacing: Spacing.s) {
                ForEach(ColorBalanceWheelTarget.threeWay) { target in
                    colorWheel(target)
                }
            }
        }
    }

    private func colorWheel(_ target: ColorBalanceWheelTarget) -> some View {
        ToneColorWheel(
            target: target,
            state: store.colorBalanceState(target),
            onChange: { store.previewColorBalance(target, state: $0) },
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() },
            onReset: { store.resetColorBalance(target) }
        )
    }

    @ViewBuilder
    private func toneSliders(_ target: ColorBalanceWheelTarget) -> some View {
        VStack(spacing: Spacing.xs) {
            switch target {
            case .highlights:
                cmySliders(cyan: $store.highCyan, magenta: $store.highTint, yellow: $store.highTemp)
                rangeSlider(value: $store.highRange, identifier: "highlights-range-slider")
            case .midtones:
                cmySliders(cyan: $store.midCyan, magenta: $store.midTint, yellow: $store.midTemp)
            case .shadows:
                cmySliders(cyan: $store.shadowCyan, magenta: $store.shadowTint, yellow: $store.shadowTemp)
                rangeSlider(value: $store.shadowRange, identifier: "shadows-range-slider")
            case .master:
                EmptyView()
            }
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

    private func rangeSlider(value: Binding<Double>, identifier: String) -> some View {
        slider(
            title: "Range",
            value: value,
            in: 1...10,
            defaultValue: 5,
            accessibilityIdentifier: identifier
        )
    }

    private func slider(
        title: String,
        value: Binding<Double>,
        in range: ClosedRange<Double>,
        defaultValue: Double,
        step: Double = 1,
        trackGradient: LinearGradient? = nil,
        unit: String? = nil,
        accessibilityIdentifier: String? = nil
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
            onDragEnded: { store.commitCurrentSettings() },
            accessibilityIdentifier: accessibilityIdentifier
        )
    }
}

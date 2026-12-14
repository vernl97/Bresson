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
                    .overlay(EditorColor.cardHairline)
                    .padding(.vertical, Spacing.xxs)

                PixelmatorPicker(
                    selection: Binding(
                        get: { store.settings.lut },
                        set: { value in store.commitSettings { $0.lut = value } }
                    ),
                    options: store.presets.luts.map { (value: $0.value, label: $0.label) },
                    accessibilityLabel: "Look",
                    accessibilityIdentifier: "look-picker"
                )
                slider(title: "Amount", keyPath: \.lut_strength, in: 0...200, defaultValue: 100, unit: "%")
                saturationSlider
            }
        }
        .accessibilityIdentifier("colour-look-card")
    }

    @ViewBuilder
    private var toneSliders: some View {
        switch colourTab.rawValue {
        case "Highlights":
            cmySliders(cyan: \.high_cyan, magenta: \.high_tint, yellow: \.high_temp)
            slider(title: "Range", keyPath: \.high_range, in: 1...10, defaultValue: 5)
        case "Shadows":
            cmySliders(cyan: \.shadow_cyan, magenta: \.shadow_tint, yellow: \.shadow_temp)
            slider(title: "Range", keyPath: \.shadow_range, in: 1...10, defaultValue: 5)
        default:
            cmySliders(cyan: \.mid_cyan, magenta: \.mid_tint, yellow: \.mid_temp)
        }
    }

    private func cmySliders(
        cyan: WritableKeyPath<WireSettings, Float>,
        magenta: WritableKeyPath<WireSettings, Float>,
        yellow: WritableKeyPath<WireSettings, Float>
    ) -> some View {
        VStack(spacing: Spacing.xs) {
            slider(title: "Cyan", keyPath: cyan, in: -75...75, defaultValue: 0, trackGradient: EditorColor.redCyanGradient)
            slider(title: "Magenta", keyPath: magenta, in: -75...75, defaultValue: 0, trackGradient: EditorColor.greenMagentaGradient)
            slider(title: "Yellow", keyPath: yellow, in: -75...75, defaultValue: 0, trackGradient: EditorColor.blueYellowGradient)
        }
    }

    private var saturationSlider: some View {
        PrecisionSlider(
            title: "Saturation",
            value: saturationBinding,
            in: 1...10,
            defaultValue: 5,
            step: 1,
            onDragBegan: { store.beginEdit() },
            onDragEnded: { store.commitCurrentSettings() },
            accessibilityIdentifier: "post-saturation-slider"
        )
    }

    private var saturationBinding: Binding<Double> {
        Binding(
            get: { Double(store.settings.post_saturation) },
            set: { value in
                store.previewSettings {
                    $0.post_saturation = UInt8(min(max(value.rounded(), 1), 10))
                }
            }
        )
    }

    private func slider(
        title: String,
        keyPath: WritableKeyPath<WireSettings, Float>,
        in range: ClosedRange<Double>,
        defaultValue: Double,
        step: Double = 1,
        trackGradient: LinearGradient? = nil,
        unit: String? = nil
    ) -> some View {
        PrecisionSlider(
            title: title,
            value: binding(for: keyPath),
            in: range,
            defaultValue: defaultValue,
            step: step,
            trackGradient: trackGradient,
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

import SwiftUI

/// White Balance card: WB-mode picker with a neutral-grey eyedropper, plus
/// Temp and Tint gradient sliders. Tint is shown on the ±150 Lightroom
/// scale (`wb_tint * 3`). Moving Temp/Tint switches the mode to Custom;
/// auto modes show their result dimmed (`isAuto`).
struct WhiteBalanceCardView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiateWithoutColor
    @State private var wbOptions: [(value: String, label: String)]

    init(store: EditorStore) {
        _store = Bindable(wrappedValue: store)
        _wbOptions = State(initialValue: store.presets.wb_modes.map {
            (value: $0.value, label: Self.label($0.label))
        })
    }

    private var isAuto: Bool {
        store.settings.wb_mode.hasPrefix("Auto")
    }

    /// `AutoWarm` etc. are wire variant names; show them as "Auto Warm".
    private static func label(_ raw: String) -> String {
        guard raw.hasPrefix("Auto"), let next = raw.dropFirst(4).first, next.isLetter else {
            return raw
        }
        return "Auto " + raw.dropFirst(4)
    }

    var body: some View {
        InspectorCard(
            title: "White Balance",
            isModified: store.sectionModified("white_balance"),
            onReset: { store.resetSection("white_balance") }
        ) {
            VStack(spacing: Spacing.s) {
                HStack(spacing: Spacing.s) {
                    PixelmatorPicker(
                        selection: $store.wbMode,
                        options: wbOptions,
                        accessibilityLabel: "White Balance Mode",
                        accessibilityIdentifier: "white-balance-mode-picker"
                    )

                    Button {
                        store.selectTool(store.activeTool == .whiteBalance ? .adjust : .whiteBalance)
                    } label: {
                        Image(systemName: "eyedropper")
                            .appText(.cardSymbol)
                            .foregroundStyle(store.activeTool == .whiteBalance ? EditorColor.accent : EditorColor.foregroundPrimary)
                    }
                    .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.controlHeight))
                    .overlay {
                        if differentiateWithoutColor, store.activeTool == .whiteBalance {
                            Circle().strokeBorder(EditorColor.accent, lineWidth: 2)
                        }
                    }
                    .help("Pick Neutral Grey (W)")
                    .accessibilityLabel("Pick Neutral Grey")
                    .accessibilityValue(store.activeTool == .whiteBalance ? "On" : "Off")
                    .accessibilityAddTraits(store.activeTool == .whiteBalance ? .isSelected : [])
                    .accessibilityIdentifier("white-balance-eyedropper")
                }

                PrecisionSlider(
                    title: "Temp",
                    value: $store.wbTempValue,
                    in: -50...50,
                    defaultValue: isAuto ? Double(store.settings.wb_temp) : 0,
                    step: 0.1,
                    trackGradient: EditorColor.tempGradient,
                    isAuto: isAuto,
                    onDragBegan: { store.beginEdit() },
                    onDragEnded: { store.commitCurrentSettings() },
                    accessibilityIdentifier: "wb-temp-slider"
                )
                PrecisionSlider(
                    title: "Tint",
                    value: $store.wbTintScaled,
                    in: -150...150,
                    defaultValue: isAuto ? Double(store.settings.wb_tint) * 3 : 0,
                    step: 1,
                    trackGradient: EditorColor.tintGradient,
                    isAuto: isAuto,
                    onDragBegan: { store.beginEdit() },
                    onDragEnded: { store.commitCurrentSettings() },
                    accessibilityIdentifier: "wb-tint-slider"
                )
            }
        }
        .onChange(of: store.presets.wb_modes) { _, modes in
            wbOptions = modes.map { (value: $0.value, label: Self.label($0.label)) }
        }
        .accessibilityIdentifier("white-balance-card")
    }
}

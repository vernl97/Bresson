import SwiftUI

/// White Balance card: WB-mode picker with a neutral-grey eyedropper, plus
/// Temp and Tint gradient sliders. Tint is shown on the ±150 Lightroom
/// scale (`wb_tint * 3`). Moving Temp/Tint switches the mode to Custom;
/// auto modes show their result dimmed (`isAuto`).
struct WhiteBalanceCardView: View {
    @Bindable var store: EditorStore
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

    private var tempBinding: Binding<Double> {
        Binding(
            get: { Double(store.settings.wb_temp) },
            set: { value in
                store.previewSettings {
                    $0.wb_temp = Float(value)
                    $0.wb_mode = "Custom"
                }
            }
        )
    }

    private var tintBinding: Binding<Double> {
        Binding(
            get: { Double(store.settings.wb_tint) * 3 },
            set: { value in
                store.previewSettings {
                    $0.wb_tint = Float(value / 3)
                    $0.wb_mode = "Custom"
                }
            }
        )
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
                        selection: Binding(
                            get: { store.settings.wb_mode },
                            set: { value in store.commitSettings { $0.wb_mode = value } }
                        ),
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
                    .help("Pick Neutral Grey (W)")
                    .accessibilityLabel("Pick Neutral Grey")
                    .accessibilityIdentifier("white-balance-eyedropper")
                }

                PrecisionSlider(
                    title: "Temp",
                    value: tempBinding,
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
                    value: tintBinding,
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

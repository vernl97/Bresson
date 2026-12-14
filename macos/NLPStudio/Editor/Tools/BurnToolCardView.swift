import SwiftUI

/// Dodge & Burn inspector card: Dodge/Burn/Erase mode, exposure in stops,
/// brush size, feather and flow, Reset (clears every stroke on this
/// frame) and Close. Exposure is disabled while erasing, as in Rust;
/// Size maps 1...100 via `BurnToolState.sizeOf`/`radiusOf`.
struct BurnToolCardView: View {
    @Bindable var store: EditorStore

    private static let modeSegments: [(value: BurnBrushMode, label: String)] =
        BurnBrushMode.allCases.map { (value: $0, label: $0.rawValue) }

    private var sizeBinding: Binding<Double> {
        Binding(
            get: { Double(BurnToolState.sizeOf(radius: store.burnState.radius)) },
            set: { store.burnState.radius = BurnToolState.radiusOf(size: Float($0)) }
        )
    }

    private var featherBinding: Binding<Double> {
        Binding(get: { Double(store.burnState.feather) }, set: { store.burnState.feather = Float($0) })
    }

    private var flowBinding: Binding<Double> {
        Binding(get: { Double(store.burnState.flow) }, set: { store.burnState.flow = Float($0) })
    }

    var body: some View {
        InspectorCard(title: "Dodge & Burn") {
            VStack(alignment: .leading, spacing: Spacing.s) {
                PixelmatorSegmentedControl(
                    selection: $store.burnState.mode,
                    segments: Self.modeSegments,
                    accessibilityLabel: "Dodge and burn mode"
                )
                .accessibilityIdentifier("burn-mode-segmented")
                PrecisionSlider(title: "Exposure", value: $store.burnState.exposure, in: 0.05...2.0,
                                defaultValue: 0.5, step: 0.05, unit: " EV",
                                accessibilityIdentifier: "burn-exposure-slider")
                    .disabled(store.burnState.mode == .erase)
                    .help("Stops of print time the brush holds back (Dodge) or adds (Burn) where it covers fully")
                PrecisionSlider(title: "Size", value: sizeBinding, in: 1...100,
                                defaultValue: Double(BurnToolState.sizeOf(radius: BurnToolState.minRadius)),
                                accessibilityIdentifier: "burn-size-slider")
                    .help("Brush size ([ and ])")
                PrecisionSlider(title: "Feather", value: featherBinding, in: 0...100, defaultValue: 50,
                                unit: "%", accessibilityIdentifier: "burn-feather-slider")
                    .help("How softly the brush's edge fades")
                PrecisionSlider(title: "Flow", value: flowBinding, in: 1...100, defaultValue: 50,
                                unit: "%", accessibilityIdentifier: "burn-flow-slider")
                    .help("How quickly a stroke builds up to its full exposure")
                HStack(spacing: Spacing.s) {
                    Spacer(minLength: Spacing.s)
                    Button("Reset") { store.burnResetAll() }
                    .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                    .disabled(store.settings.burn.isEmpty)
                    .help("Remove every stroke from this frame")
                    .accessibilityIdentifier("burn-reset")
                    Button("Close") { store.activeTool = .adjust }
                        .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                        .accessibilityIdentifier("burn-close")
                }
            }
        }
        .accessibilityIdentifier("burn-tool-card")
    }
}

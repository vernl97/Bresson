import SwiftUI

/// Spot Edit inspector card: Clone/Heal mode, brush size and opacity for
/// the selected spot (or the next one), Reset (clears every spot on this
/// frame) and Close. Size maps 1...100 via `HealToolState.sizeOf`/
/// `radiusOf`, exactly as in Rust.
struct HealToolCardView: View {
    @Bindable var store: EditorStore

    private var sizeBinding: Binding<Double> {
        Binding(
            get: { Double(HealToolState.sizeOf(radius: store.healState.radius)) },
            set: { store.healState.radius = HealToolState.radiusOf(size: Float($0)) }
        )
    }

    private var opacityBinding: Binding<Double> {
        Binding(get: { Double(store.healState.opacity) }, set: { store.healState.opacity = Float($0) })
    }

    var body: some View {
        InspectorCard(title: "Spot Edit") {
            VStack(alignment: .leading, spacing: Spacing.s) {
                PixelmatorSegmentedControl(
                    selection: $store.healState.mode,
                    labels: ["Clone", "Heal"],
                    accessibilityLabel: "Heal mode"
                )
                .accessibilityIdentifier("heal-mode-segmented")
                PrecisionSlider(title: "Size", value: sizeBinding, in: 1...100,
                                defaultValue: Double(HealToolState.sizeOf(radius: HealToolState.minRadius)),
                                accessibilityIdentifier: "heal-size-slider")
                    .help("Size of the selected spot, or of the next one ([ and ])")
                PrecisionSlider(title: "Opacity", value: opacityBinding, in: 0...100, defaultValue: 100,
                                unit: "%", accessibilityIdentifier: "heal-opacity-slider")
                    .help("How much of the selected spot, or of the next one, shows")
                HStack(spacing: Spacing.s) {
                    Spacer(minLength: Spacing.s)
                    Button("Reset") { store.healResetAll() }
                    .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                    .disabled(store.settings.heal.isEmpty)
                    .help("Remove every spot from this frame; Delete removes the selected one")
                    .accessibilityIdentifier("heal-reset")
                    Button("Close") { store.activeTool = .adjust }
                        .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                        .accessibilityIdentifier("heal-close")
                }
            }
        }
        .accessibilityIdentifier("heal-tool-card")
    }
}

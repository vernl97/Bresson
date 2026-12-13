import SwiftUI

/// Floating Liquid Glass right inspector: header, scrolling adjustment
/// cards (no glass-on-glass inside — cards are flat translucent fills on
/// the single panel glass), and a pinned dual-pill Compare/Reset footer.
struct InspectorContainerView: View {
    @Bindable var store: EditorStore

    private var isAdjustTool: Bool { store.activeTool == .adjust }

    var body: some View {
        VStack(spacing: 0) {
            inspectorHeader

            ScrollView(.vertical) {
                VStack(spacing: Spacing.s) {
                    if isAdjustTool {
                        adjustCards
                    } else {
                        activeToolCard
                    }
                }
                .padding(.horizontal, Spacing.m)
                .padding(.bottom, Spacing.m)
            }
            .scrollIndicators(.hidden)
            .scrollEdgeEffectStyle(.hard, for: .top)
            .scrollEdgeEffectStyle(.hard, for: .bottom)

            if isAdjustTool {
                inspectorFooter
            }
        }
        .frame(width: EditorMetrics.inspectorWidth)
        .inspectorPanel()
        .accessibilityIdentifier("editor-inspector")
    }

    @ViewBuilder
    private var adjustCards: some View {
        convertOrProfileRow
        HistogramCardView(store: store)

        if store.isConverted {
            WhiteBalanceCardView(store: store)
            BasicToneCardView(store: store)
            ColourLookCardView(store: store)
            FinishingCardView(store: store)
        } else {
            Text("This negative is not converted yet. Convert it to edit tone and colour; film details are preserved either way.")
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundTertiary)
                .multilineTextAlignment(.center)
                .padding(Spacing.m)
        }
    }

    private var inspectorHeader: some View {
        HStack(spacing: Spacing.s) {
            Text(headerTitle)
                .appText(.panelTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .lineLimit(1)

            Spacer()

            if isAdjustTool {
                Button {
                    withAnimation(EditorAnimation.controlSpring) { store.showPrintCurves.toggle() }
                } label: {
                    Image(systemName: store.showPrintCurves ? "chart.bar" : "point.topleft.down.to.point.bottomright.curvepath")
                        .appText(.panelSymbol)
                        .contentTransition(.symbolEffect(.replace))
                }
                .buttonStyle(PixelmatorIconButtonStyle())
                .help(store.showPrintCurves ? "Show Histogram" : "Show Print Curves")
                .accessibilityIdentifier("inspector-histogram-curves-toggle")

                Menu {
                    Button("Re-convert…") { store.openConvertDialog() }
                    Button("Save as Default") { store.saveAsDefault() }
                    Button("Apply Default") { store.applyDefault() }
                } label: {
                    Image(systemName: "ellipsis")
                        .appText(.panelSymbol)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                        .frame(width: EditorMetrics.iconButtonDiameter, height: EditorMetrics.iconButtonDiameter)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .frame(width: EditorMetrics.iconButtonDiameter, height: EditorMetrics.iconButtonDiameter)
                .accessibilityLabel("Inspector options")
            }
        }
        .padding(.horizontal, Spacing.m)
        .padding(.top, Spacing.m)
        .padding(.bottom, Spacing.s)
    }

    private var headerTitle: String {
        switch store.activeTool {
        case .adjust: "Color Adjustments"
        case .whiteBalance: "White Balance"
        case .crop: "Crop & Straighten"
        case .heal: "Spot Edit"
        case .burn: "Dodge & Burn"
        }
    }

    @ViewBuilder
    private var activeToolCard: some View {
        switch store.activeTool {
        case .crop:
            CropToolCardView(store: store)
        case .heal:
            HealToolCardView(store: store)
        case .burn:
            BurnToolCardView(store: store)
        case .whiteBalance:
            if store.isConverted {
                WhiteBalanceCardView(store: store)
            } else {
                convertOrProfileRow
            }
        case .adjust:
            EmptyView()
        }
    }

    @ViewBuilder
    private var convertOrProfileRow: some View {
        if !store.isConverted || store.analysisStale {
            Button {
                store.openConvertDialog()
            } label: {
                Text(convertButtonTitle)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PixelmatorPrimaryButtonStyle())
            .help("Choose the conversion options and analyse this frame")
            .accessibilityIdentifier("inspector-convert")
        } else {
            PixelmatorPicker(
                selection: Binding(
                    get: { store.settings.tone_profile },
                    set: { value in store.commitSettings { $0.tone_profile = value } }
                ),
                options: store.presets.tone_profiles.map { (value: $0.value, label: $0.label) },
                accessibilityLabel: "Tone Profile",
                accessibilityIdentifier: "inspector-tone-profile-picker"
            )

            Button {
                store.copyFromLast()
            } label: {
                Text("Copy from Last")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PixelmatorPillButtonStyle())
            .disabled(!(store.editor?.can_paste_prev ?? false))
            .help("Apply the settings of the frame you edited before this one")
            .accessibilityIdentifier("inspector-copy-from-last")
        }
    }

    private var convertButtonTitle: String {
        store.isConverted && store.analysisStale ? "Re-convert (settings changed)" : "Convert Negative"
    }

    private var inspectorFooter: some View {
        HStack(spacing: Spacing.s) {
            Button {
                withAnimation(EditorAnimation.controlSpring) {
                    store.showBefore.toggle()
                    if store.showBefore { store.showSplit = false }
                }
            } label: {
                Image(systemName: "rectangle.lefthalf.inset.filled.arrow.left")
                    .appText(.panelSymbol)
                    .foregroundStyle(store.showBefore ? EditorColor.accent : EditorColor.foregroundPrimary)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PixelmatorPillButtonStyle())
            .help("Before / After (B)")
            .accessibilityIdentifier("inspector-compare")

            Button {
                store.resetAllEdits()
            } label: {
                Text("Reset")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PixelmatorPillButtonStyle())
            .disabled(!(store.editor?.can_reset ?? false))
            .help("Reset all edits to the defaults (Undo brings them back)")
            .accessibilityIdentifier("inspector-reset-all")
        }
        .padding(.horizontal, Spacing.m)
        .padding(.vertical, Spacing.m)
    }
}

import SwiftUI

/// Floating Liquid Glass right inspector: header, scrolling adjustment
/// cards (no glass-on-glass inside — cards are flat translucent fills on
/// the single panel glass), and a pinned dual-pill Compare/Reset footer.
struct InspectorContainerView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiateWithoutColor

    private var isAdjustTool: Bool { store.activeTool == .adjust }

    var body: some View {
        VStack(spacing: 0) {
            inspectorHeader

            ScrollView(.vertical) {
                VStack(spacing: Spacing.s) {
                    // The outgoing cards and the incoming tool card overlap
                    // while they crossfade, so the swap does not shove the
                    // scroll content around.
                    ZStack(alignment: .top) {
                        if isAdjustTool {
                            VStack(spacing: Spacing.s) { adjustCards }
                                .transition(contentSwap)
                        } else {
                            VStack(spacing: Spacing.s) { activeToolCard }
                                .id(store.activeTool)
                                .transition(contentSwap)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                }
                .padding(.horizontal, Spacing.l)
                .padding(.top, Spacing.l)
                .padding(.bottom, Spacing.l)
                .frame(width: EditorMetrics.inspectorWidth, alignment: .top)
            }
            .scrollIndicators(.hidden)
            .scrollEdgeEffectStyle(.hard, for: .top)
            .scrollEdgeEffectStyle(.hard, for: .bottom)

            ZStack(alignment: .bottom) {
                if isAdjustTool {
                    inspectorFooter
                        .transition(.opacity)
                } else if store.activeTool == .crop {
                    cropFooter
                        .transition(.opacity)
                }
            }
        }
        .frame(width: EditorMetrics.inspectorWidth)
        .animation(reduceMotion ? nil : EditorAnimation.inspectorSwap, value: store.activeTool)
        .inspectorPanel()
        .accessibilityIdentifier("editor-inspector")
    }

    /// The card swap: a quick fade with a few points of travel, so the
    /// sidebar changes content without the rest of the window reacting.
    private var contentSwap: AnyTransition {
        reduceMotion ? .opacity : .opacity.combined(with: .offset(y: Spacing.xs))
    }

    @ViewBuilder
    private var adjustCards: some View {
        convertOrProfileRow
        HistogramCardView(store: store)
        copyFromLastRow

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
                .padding(Spacing.l)
        }
    }

    /// A panel-width hairline, used as the panel's section rule.
    private var hairline: some View {
        Rectangle()
            .fill(EditorColor.cardHairline)
            .frame(height: EditorMetrics.hairlineWidth)
    }

    /// Copy from Last sits between two rules under the histogram, as in
    /// the reference inspector.
    @ViewBuilder
    private var copyFromLastRow: some View {
        if store.isConverted && !store.analysisStale {
            VStack(spacing: Spacing.s) {
                hairline
                Button {
                    store.copyFromLast()
                } label: {
                    Text("Copy from Last")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(PixelmatorPillButtonStyle())
                .disabled(!store.canPastePrev)
                .help("Apply the settings of the frame you edited before this one")
                .accessibilityIdentifier("inspector-copy-from-last")
                hairline
            }
        }
    }

    private var inspectorHeader: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.s) {
                Text(headerTitle)
                    .appText(.panelTitle)
                    .foregroundStyle(EditorColor.foregroundPrimary)
                    .lineLimit(1)
                    .contentTransition(.opacity)
                    .animation(reduceMotion ? nil : EditorAnimation.inspectorSwap, value: headerTitle)

                Spacer()

                if isAdjustTool {
                    Button {
                        withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) { store.showPrintCurves.toggle() }
                    } label: {
                        Image(systemName: store.showPrintCurves ? "chart.bar" : "point.topleft.down.to.point.bottomright.curvepath")
                            .appText(.panelSymbol)
                            .contentTransition(.symbolEffect(.replace))
                    }
                    .buttonStyle(PixelmatorIconButtonStyle())
                    .help(store.showPrintCurves ? "Show Histogram" : "Show Print Curves")
                    .accessibilityLabel(store.showPrintCurves ? "Show Histogram" : "Show Print Curves")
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
            .frame(minHeight: EditorMetrics.iconButtonDiameter)
            .padding(.horizontal, Spacing.l)
            .padding(.top, Spacing.l)
            .padding(.bottom, Spacing.xs)

            hairline
                .padding(.horizontal, Spacing.l)
        }
    }

    private var headerTitle: String {
        switch store.activeTool {
        case .adjust: "Color Adjustments"
        case .whiteBalance: "White Balance"
        case .crop: "Crop"
        case .heal: "Spot Edit"
        case .burn: "Dodge & Burn"
        }
    }

    /// Whether the pending crop differs from the committed frame, so Reset
    /// is only offered when it would do something.
    private var cropIsModified: Bool {
        let base = store.settings
        let pending = store.cropState
        guard pending.insets.count == 4 else { return false }
        let baseInsets = base.crop.count == 4 ? base.crop : [0, 0, 0, 0]
        let baseAspect = base.crop_aspect == "Free" ? "Original" : base.crop_aspect
        return pending.insets != baseInsets
            || abs(pending.angle - base.straighten) > 0.001
            || pending.aspect != baseAspect
            || pending.rotation != base.rotation
            || pending.flipH != base.flip_h
    }

    /// Pinned crop footer from the reference: Reset above Cancel/Apply.
    private var cropFooter: some View {
        VStack(spacing: Spacing.m) {
            Rectangle()
                .fill(EditorColor.cardHairline)
                .frame(height: EditorMetrics.hairlineWidth)
                .padding(.bottom, Spacing.xs)

            Button {
                store.resetCrop()
            } label: {
                Text("Reset")
            }
            .buttonStyle(CropWideButtonStyle())
            .disabled(!cropIsModified)
            .help("Back to the whole frame, unstraightened")
            .accessibilityIdentifier("crop-reset")

            HStack(spacing: Spacing.m) {
                Button {
                    store.cancelCrop()
                } label: {
                    Text("Cancel")
                }
                .buttonStyle(CropWideButtonStyle())
                .help("Discard the pending crop (Esc)")
                .accessibilityIdentifier("crop-tool-cancel")

                Button {
                    store.applyCrop()
                } label: {
                    Text("Apply")
                }
                .buttonStyle(CropWideButtonStyle(isProminent: true))
                .help("Apply the crop (Return)")
                .accessibilityIdentifier("crop-apply")
            }
        }
        .padding(.horizontal, Spacing.l)
        .padding(.vertical, Spacing.l)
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
                selection: $store.toneProfile,
                options: store.presets.tone_profiles.map { (value: $0.value, label: $0.label) },
                accessibilityLabel: "Tone Profile",
                accessibilityIdentifier: "inspector-tone-profile-picker"
            )
        }
    }

    private var convertButtonTitle: String {
        store.isConverted && store.analysisStale ? "Re-convert (settings changed)" : "Convert Negative"
    }

    private var inspectorFooter: some View {
        HStack(spacing: Spacing.s) {
            Button {
                withAnimation(reduceMotion ? nil : EditorAnimation.controlSpring) {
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
            .overlay {
                if differentiateWithoutColor, store.showBefore {
                    Capsule().strokeBorder(EditorColor.accent, lineWidth: 2)
                }
            }
            .help("Before / After (B)")
            .accessibilityLabel("Before / After")
            .accessibilityValue(store.showBefore ? "On" : "Off")
            .accessibilityAddTraits(store.showBefore ? .isSelected : [])
            .accessibilityIdentifier("inspector-compare")

            Button {
                store.resetAllEdits()
            } label: {
                Text("Reset")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PixelmatorPillButtonStyle())
            .disabled(!store.canReset)
            .help("Reset all edits to the defaults (Undo brings them back)")
            .accessibilityIdentifier("inspector-reset-all")
        }
        .padding(.horizontal, Spacing.l)
        .padding(.vertical, Spacing.l)
    }
}

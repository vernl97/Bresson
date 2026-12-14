import SwiftUI

/// Floating Liquid Glass HUD over the canvas: info card and Before/After
/// badges, the top-center instruction/legend/hint pill, the live pixel
/// readout, and the contextual tool bar while Crop, Heal or Burn is on.
/// Badges and pills are glass elements grouped in one container; buttons
/// inside the tool bar keep their solid pill styles (no glass-on-glass).
/// Each cluster is a leaf view so high-frequency readout updates only
/// re-evaluate the readout badge instead of the whole HUD tree.
struct CanvasHudOverlay: View {
    @Bindable var store: EditorStore

    var body: some View {
        GlassEffectContainer(spacing: Spacing.s) {
            ZStack {
                TopLeadingHudCluster(store: store)
                TopTrailingHudCluster(store: store)
                TopCenterHudPill(store: store)
                PixelReadoutBadge(store: store)
                BottomCenterHudToolBar(store: store)
            }
        }
        .accessibilityIdentifier("canvas-hud")
    }
}

// MARK: - Top-left: info card + Before badge

private struct TopLeadingHudCluster: View {
    @Bindable var store: EditorStore

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            if store.showInfo { infoCard }
            if store.showBefore || store.showSplit { HudBadge(text: "Before") }
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .padding(Spacing.l)
    }

    private var infoCard: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text(store.fileName)
                .appText(.cardTitle.original)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .lineLimit(1)
            if let rollName = store.rollName, !rollName.isEmpty {
                Text(rollName).appText(.caption).foregroundStyle(EditorColor.foregroundSecondary).lineLimit(1)
            }
            if let dims = pixelDimensions {
                Text(dims).appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
            }
            Text(conversionLine).appText(.caption).foregroundStyle(EditorColor.foregroundSecondary).lineLimit(1)
            Text(store.filmStockName)
                .appText(.caption.original)
                .foregroundStyle(EditorColor.foregroundTertiary)
                .lineLimit(1)
        }
        .padding(Spacing.m)
        .glassEffect(.regular, in: .rect(cornerRadius: Radius.card))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("canvas-info-card")
    }

    private var pixelDimensions: String? {
        if let full = store.editor?.full_size, full.count >= 2 {
            return "\(full[0]) × \(full[1]) px"
        }
        if let neg = store.metalNeg { return "\(neg.width) × \(neg.height) px" }
        return nil
    }

    private var conversionLine: String {
        if store.showBefore { return "Before: without slider edits" }
        guard store.isConverted else { return "Not converted" }
        return store.editor?.frame.is_roll == true
            ? "Roll balance · \(store.toneProfileName)"
            : store.toneProfileName
    }
}

// MARK: - Top-right: After badge (split view, inside the visible area)

private struct TopTrailingHudCluster: View {
    @Bindable var store: EditorStore

    var body: some View {
        VStack {
            if store.showSplit { HudBadge(text: "After") }
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
        .padding(Spacing.l)
    }
}

private struct HudBadge: View {
    let text: String

    var body: some View {
        Text(text)
            .appText(.hudBadge)
            .foregroundStyle(EditorColor.foregroundPrimary)
            .padding(.horizontal, Spacing.m)
            .padding(.vertical, Spacing.xs)
            .glassEffect(.regular, in: .capsule)
            .accessibilityIdentifier("canvas-\(text.lowercased())-badge")
    }
}

// MARK: - Top-center: instruction, legend or hint pill

private struct TopCenterHudPill: View {
    @Bindable var store: EditorStore

    var body: some View {
        if let message = topCenterMessage {
            Text(message)
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, Spacing.l)
                .padding(.vertical, Spacing.s)
                .glassEffect(.regular, in: .capsule)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .padding(.top, Spacing.l)
                .accessibilityIdentifier("canvas-top-center-pill")
        }
    }

    private var topCenterMessage: String? {
        switch store.activeTool {
        case .whiteBalance:
            return store.pickingFilmBase
                ? "Click the unexposed film border · Esc to cancel"
                : "Click a neutral grey area · Esc to cancel"
        case .crop:
            return store.cropState.levelArmed
                ? "Drag along something that should be level or upright · Esc to cancel"
                : nil
        case .heal:
            guard store.settings.heal.isEmpty else { return nil }
            return "Click a speck or paint over a hair to heal it · [ ] change the size · Space-drag to pan"
        case .burn:
            guard store.settings.burn.isEmpty, store.burnState.pendingStroke == nil else { return nil }
            return "Drag to dodge or burn · Alt swaps them · [ ] change the size"
        case .adjust:
            switch (store.showHighlightClipping, store.showShadowClipping) {
            case (true, true):
                return "Clipping · red: blown highlights · blue: blocked shadows · J"
            case (true, false):
                return "Clipping · red: blown highlights · J"
            case (false, true):
                return "Clipping · blue: blocked shadows · J"
            case (false, false):
                return nil
            }
        }
    }
}

// MARK: - Bottom-left: live pixel readout

private struct PixelReadoutBadge: View {
    @Bindable var store: EditorStore

    var body: some View {
        if let readout = store.readoutText, store.activeTool != .crop {
            Text(readout)
                .appText(.hudBadge)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .padding(.horizontal, Spacing.m)
                .padding(.vertical, Spacing.xs)
                .glassEffect(.regular, in: .capsule)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                .padding(Spacing.l)
                .accessibilityIdentifier("canvas-pixel-readout")
        }
    }
}

// MARK: - Bottom-center: contextual tool bar

private struct BottomCenterHudToolBar: View {
    @Bindable var store: EditorStore

    private static let healOverlayOptions: [(value: HealOverlayMode, label: String)] =
        HealOverlayMode.allCases.map { (value: $0, label: $0.rawValue) }

    private var sensitivityBinding: Binding<Double> {
        Binding(get: { Double(store.healState.visualizeLevel) }, set: { store.healState.visualizeLevel = Float($0) })
    }

    var body: some View {
        if store.activeTool == .heal || store.activeTool == .burn {
            HStack(spacing: Spacing.m) {
                toolBarControls
                Button("Done") { doneActiveTool() }
                    .buttonStyle(PixelmatorPrimaryButtonStyle(isCompact: true))
                    .accessibilityIdentifier("canvas-tool-done")
            }
            .padding(.horizontal, Spacing.l)
            .padding(.vertical, Spacing.s)
            .glassEffect(.regular, in: .capsule)
            .frame(maxHeight: .infinity, alignment: .bottom)
            .padding(.bottom, Spacing.l)
            .accessibilityIdentifier("canvas-tool-bar")
        }
    }

    @ViewBuilder
    private var toolBarControls: some View {
        switch store.activeTool {
        case .heal:
            Text("Tool Overlay").appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
            PixelmatorPicker(
                selection: $store.healState.overlayMode,
                options: Self.healOverlayOptions
            )
            .frame(width: EditorMetrics.zoomSliderWidth + EditorMetrics.valueFieldWidth / 2)
            .accessibilityIdentifier("heal-overlay-picker")
            PixelmatorToggle("Visualize Spots", isOn: $store.healState.visualizeSpots)
                .accessibilityIdentifier("heal-visualize-toggle")
            PrecisionSlider(title: "Sensitivity", value: sensitivityBinding, in: 0...1, defaultValue: 0.5, step: 0.05)
                .disabled(!store.healState.visualizeSpots)
                .frame(width: EditorMetrics.sliderScrubPointsForFullRange)
                .accessibilityIdentifier("heal-visualize-level")
        case .burn:
            PixelmatorToggle("Show Overlay (O)", isOn: $store.burnState.showOverlay)
                .accessibilityIdentifier("burn-overlay-toggle")
        default:
            EmptyView()
        }
    }

    private func doneActiveTool() {
        withAnimation(EditorAnimation.controlSpring) {
            if store.activeTool == .crop {
                store.applyCrop()
            } else {
                store.selectTool(.adjust)
            }
        }
    }
}

import AppKit
import SwiftUI

/// Native macOS 26 unified Liquid Glass toolbar shared by the Editor and
/// Roll views: leading navigation + zoom/size pill, centered tool rail
/// (Editor) or filter pills (Roll), and trailing actions + More menu.
struct EditorToolbarContent: ToolbarContent {
    @Bindable var store: EditorStore

    private var inRollView: Bool { !store.hasOpenFrame && store.hasOpenRoll }

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            if store.hasOpenFrame {
                Button {
                    store.leaveEditor()
                } label: {
                    Label("Back to Roll", systemImage: "chevron.left")
                }
                .help("Back to Roll (Esc)")

                Button {
                    EditorMotion.withAnimation(EditorAnimation.panelSpring) { store.showFilmstrip.toggle() }
                } label: {
                    Label("Filmstrip", systemImage: "sidebar.left")
                }
                .help("Toggle Filmstrip Sidebar (F)")
                // Hairline in the gap before this button. A separator
                // *item* here makes the toolbar group stretch (and the
                // framed Divider drew horizontal/invisible), while an
                // overlay does not affect item layout.
                .overlay(alignment: .leading) {
                    Rectangle()
                        .fill(EditorColor.toolbarSeparator)
                        .frame(width: EditorMetrics.hairlineWidth, height: Spacing.l + Spacing.xs)
                        .accessibilityHidden(true)
                }
            }

            if inRollView {
                Button {
                    store.showFilmSheet = true
                } label: {
                    Label("Roll Info", systemImage: "film")
                }
                .help("Roll Info: Film Stock, Camera & Notes")
            }
        }

        if store.hasOpenFrame || inRollView {
            ToolbarSpacer(.fixed, placement: .navigation)

            // The zoom/size pill opts out of the shared Liquid Glass
            // capsule so it renders as its own pill, separate from the
            // Back/Filmstrip (or Roll Info) group across the spacer.
            ToolbarItem(placement: .navigation) {
                if store.hasOpenFrame {
                    EditorZoomPill(store: store)
                } else {
                    RollSizeSliderPill(store: store)
                }
            }
            .sharedBackgroundVisibility(.hidden)
        }

        ToolbarItemGroup(placement: .principal) {
            if inRollView, store.hasRollFrames {
                RollFilterPills(store: store)
            }
        }

        if store.hasOpenFrame {
            // Own glass capsule (like the zoom pill) so the trailing padding
            // below widens the gap to the trailing-actions pill instead of
            // being absorbed into the shared system capsule.
            ToolbarItem(placement: .primaryAction) {
                EditorToolRail(store: store)
            }
            .sharedBackgroundVisibility(.hidden)
            ToolbarSpacer(.fixed, placement: .primaryAction)
            ToolbarItemGroup(placement: .primaryAction) {
                EditorTrailingItems(store: store)
            }
        } else if inRollView {
            ToolbarItemGroup(placement: .primaryAction) {
                RollFlagItems(store: store)
            }
            ToolbarSpacer(.fixed, placement: .primaryAction)
            ToolbarItemGroup(placement: .primaryAction) {
                RollTrailingItems(store: store)
            }
        }
    }
}

// MARK: - Editor leaf items

/// Leaf so zoom ticks only rebuild the pill, not the whole toolbar.
private struct EditorZoomPill: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: Spacing.m) {
            Button {
                store.setZoom(store.zoom / 1.25, animated: !reduceMotion)
            } label: {
                Label("Zoom Out", systemImage: "minus")
                    .labelStyle(.iconOnly)
                    .appText(.zoomStepSymbol)
                    .opacity(0.5)
            }
            .buttonStyle(.plain)

            Slider(value: $store.zoomValue, in: 0.25...8.0)
                .controlSize(.small)
                .tint(EditorColor.accent)
                .frame(width: EditorMetrics.zoomSliderWidth)
                .accessibilityLabel("Zoom")

            Button {
                store.setZoom(store.zoom * 1.25, animated: !reduceMotion)
            } label: {
                Label("Zoom In", systemImage: "plus")
                    .labelStyle(.iconOnly)
                    .appText(.zoomStepSymbol)
                    .opacity(0.5)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, Spacing.s)
        .frame(height: EditorMetrics.toolbarPillHeight)
        .glassEffect(.regular, in: .capsule)
        .padding(.leading, Spacing.m)
        .help("Zoom \(Int(store.zoom * 100))% (100% = Fit)")
    }
}

private struct EditorToolRail: View {
    @Bindable var store: EditorStore

    private static let tools: [EditorTool] = [.adjust, .crop, .heal, .burn]

    var body: some View {
        HStack(spacing: Spacing.xs) {
            ForEach(Self.tools) { tool in
                Button {
                    selectTool(tool)
                } label: {
                    Label(Self.title(for: tool), systemImage: Self.symbol(for: tool))
                        .labelStyle(.iconOnly)
                }
                .buttonStyle(PixelmatorToolButtonStyle(
                    isActive: isActive(tool),
                    diameter: EditorMetrics.compactToolButtonDiameter
                ))
                .help("\(Self.title(for: tool)) (\(Self.shortcut(for: tool)))")
                .accessibilityAddTraits(isActive(tool) ? .isSelected : [])
            }
        }
        .padding(.horizontal, Spacing.xs)
        .frame(height: EditorMetrics.toolbarPillHeight)
        .glassEffect(.regular, in: .capsule)
        // Same Spacing.m the zoom pill adds after the fixed spacer on the
        // leading side, so both pill pairs share one gap.
        .padding(.trailing, Spacing.m)
    }

    /// Adjust is active only while its inspector panel is open, since the
    /// button toggles that panel.
    private func isActive(_ tool: EditorTool) -> Bool {
        store.activeTool == tool && (tool != .adjust || store.showInspector)
    }

    private func selectTool(_ tool: EditorTool) {
        let newTool = (store.activeTool == tool && tool != .adjust) ? EditorTool.adjust : tool
        store.selectTool(newTool)
    }

    private static func symbol(for tool: EditorTool) -> String {
        switch tool {
        case .adjust: "slider.horizontal.3"
        case .whiteBalance: "eyedropper"
        case .crop: "crop.rotate"
        case .heal: "bandage"
        case .burn: "paintbrush.pointed"
        }
    }

    private static func title(for tool: EditorTool) -> String {
        switch tool {
        case .adjust: "Color Adjustments"
        case .whiteBalance: "White Balance"
        case .crop: "Crop & Straighten"
        case .heal: "Spot Healing"
        case .burn: "Dodge & Burn"
        }
    }

    private static func shortcut(for tool: EditorTool) -> String {
        switch tool {
        case .adjust: "Esc"
        case .whiteBalance: "W"
        case .crop: "C"
        case .heal: "Q"
        case .burn: "K"
        }
    }
}

private struct EditorTrailingItems: View {
    @Bindable var store: EditorStore

    var body: some View {
        Button {
            let clockwise = NSEvent.modifierFlags.contains(.option)
            store.rotate(clockwise: clockwise)
        } label: {
            Label("Rotate Left", systemImage: "rotate.left")
        }
        .help("Rotate Left (⌘[) · Option-click to Rotate Right (⌘])")

        ExportMenuButton(store: store, disabled: false)

        Menu {
            Button("Copy Settings (⌘C)") { store.copySettings() }
            Button("Paste Settings (⌘V)") { store.pasteSettings() }
                .disabled(!(store.roll?.has_clipboard ?? false))
            Button("Paste Settings to All Frames") { store.pasteSettingsToAll() }
                .disabled(!(store.roll?.has_clipboard ?? false))
            Divider()
            Button("Save as Default") { store.saveAsDefault() }
            Button("Apply Default") { store.applyDefault() }
            Divider()
            Button("Film & Roll…") { store.showFilmSheet = true }
            Toggle("Show Print Curves", isOn: $store.showPrintCurves)
            Toggle("Show Info Overlay (I)", isOn: $store.showInfo)
            Divider()
            Button("Keyboard Shortcuts (?)") { store.showShortcuts = true }
            Button("Re-convert…") { store.openConvertDialog() }
            Button("Unconvert") { store.unconvert() }
                .disabled(!store.isConverted)
            Divider()
            Button("Open Photos/Folder… (⌘O)") { store.openPanel() }
        } label: {
            Label("More", systemImage: "ellipsis")
        }
        .menuIndicator(.hidden)
    }
}

// MARK: - Roll leaf items

private struct RollFlagItems: View {
    @Bindable var store: EditorStore

    var body: some View {
        let hasSelection = !(store.roll?.selected.isEmpty ?? true)

        Button {
            store.toggleSelectionFlag(.pick)
        } label: {
            Label("Pick", systemImage: store.selectionHasFlag(.pick) ? "flag.fill" : "flag")
        }
        .disabled(!hasSelection)
        .help("Pick Selected Frames (P)")

        Button {
            store.toggleSelectionFlag(.reject)
        } label: {
            Label("Reject", systemImage: store.selectionHasFlag(.reject) ? "xmark.circle.fill" : "xmark.circle")
        }
        .disabled(!hasSelection)
        .help("Reject Selected Frames (X)")
    }
}

private struct RollTrailingItems: View {
    @Bindable var store: EditorStore

    var body: some View {
        let roll = store.roll
        let hasSelection = !(roll?.selected.isEmpty ?? true)
        let hasShown = !(roll?.shown.isEmpty ?? true)
        let hasClipboard = roll?.has_clipboard ?? false
        let selectedCount = roll?.selected.count ?? 0
        let hasExportTargets = store.hasExportTargets
        let hasConvertTargets = hasSelection || hasShown

        Button {
            let clockwise = NSEvent.modifierFlags.contains(.option)
            store.rotateSelection(clockwise: clockwise)
        } label: {
            Label("Rotate Left", systemImage: "rotate.left")
        }
        .disabled(!hasSelection)
        .help("Rotate Left (⌘[) · Option-click to Rotate Right (⌘])")

        ExportMenuButton(store: store, disabled: !hasExportTargets)

        Menu {
            Button("Select All (⌘A)") { store.selectAllShown() }
                .disabled(!hasShown)
            Button("Copy Settings (⌘C)") { store.copySettings() }
                .disabled(selectedCount != 1)
            Button("Paste Settings (⌘V)") { store.pasteSettings() }
                .disabled(!hasClipboard || !hasSelection)
            Divider()
            Button("Convert…") { store.openConvertFor(convertTargets()) }
                .disabled(!hasConvertTargets)
            Button("Detect Frame") { store.detectFrames(convertTargets()) }
                .disabled(!hasConvertTargets)
            Button("Contact Sheet") { store.makeContactSheet() }
                .disabled(!hasExportTargets)
            Divider()
            Button("Film & Roll…") { store.showFilmSheet = true }
            Toggle("Show Negatives (N)", isOn: $store.showNegativesValue)
            Button("Keyboard Shortcuts (?)") { store.showShortcuts = true }
            Divider()
            Button("Open Photos/Folder… (⌘O)") { store.openPanel() }
        } label: {
            Label("More", systemImage: "ellipsis")
        }
        .menuIndicator(.hidden)
    }

    /// Selected frames if any, otherwise every shown frame.
    private func convertTargets() -> [Int] {
        guard let roll = store.roll else { return [] }
        return roll.selected.isEmpty ? roll.shown : roll.selected
    }
}

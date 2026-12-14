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
                    withAnimation(EditorAnimation.panelSpring) { store.showFilmstrip.toggle() }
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
                        .fill(Color.white.opacity(0.25))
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
            if store.hasOpenFrame {
                EditorViewActions(store: store)
            } else if inRollView, !(store.roll?.frames.isEmpty ?? true) {
                RollFilterPills(store: store)
            }
        }

        if store.hasOpenFrame {
            ToolbarItem(placement: .primaryAction) {
                EditorToolRail(store: store)
            }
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

    var body: some View {
        HStack(spacing: Spacing.m) {
            Button {
                store.setZoom(store.zoom / 1.25, animated: true)
            } label: {
                Image(systemName: "minus")
                    .appText(.zoomStepSymbol)
                    .opacity(0.5)
            }
            .buttonStyle(.plain)

            Slider(
                value: Binding(
                    get: { store.zoom },
                    set: { store.setZoom($0) }
                ),
                in: 0.25...8.0
            )
            .controlSize(.small)
            .tint(EditorColor.accent)
            .frame(width: EditorMetrics.zoomSliderWidth)

            Button {
                store.setZoom(store.zoom * 1.25, animated: true)
            } label: {
                Image(systemName: "plus")
                    .appText(.zoomStepSymbol)
                    .opacity(0.5)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, Spacing.s)
        .frame(height: EditorMetrics.toolbarPillHeight)
        .glassEffect(.regular, in: .capsule)
        .padding(.leading, Spacing.s)
        .help("Zoom \(Int(store.zoom * 100))% (100% = Fit)")
    }
}

private struct EditorToolRail: View {
    @Bindable var store: EditorStore

    private static let tools: [EditorTool] = [.adjust, .crop, .heal, .burn]

    var body: some View {
        HStack(spacing: Spacing.xs) {
            ForEach(Array(Self.tools.enumerated()), id: \.offset) { _, tool in
                Button {
                    selectTool(tool)
                } label: {
                    Image(systemName: Self.symbol(for: tool))
                }
                .buttonStyle(PixelmatorToolButtonStyle(
                    isActive: isActive(tool),
                    diameter: EditorMetrics.compactToolButtonDiameter
                ))
                .help("\(Self.title(for: tool)) (\(Self.shortcut(for: tool)))")
            }
        }
        .padding(.horizontal, Spacing.xs)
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

/// Canvas view toggles that sit in their own centered pill.
private struct EditorViewActions: View {
    @Bindable var store: EditorStore

    var body: some View {
        Button {
            withAnimation(EditorAnimation.controlSpring) {
                store.showSplit.toggle()
                if store.showSplit { store.showBefore = false }
            }
        } label: {
            Label("Split View", systemImage: "rectangle.split.2x1")
        }
        .help("Split Before/After (⇧B)")

        Button {
            store.toggleClipping()
        } label: {
            Label("Clipping", systemImage: "exclamationmark.triangle")
        }
        .help("Show Clipping (J)")

        Button {
            store.toggleFlag()
        } label: {
            Label("Pick", systemImage: store.editor?.frame.flag == .pick ? "flag.fill" : "flag")
        }
        .help("Pick Frame (P)")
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

        ExportMenu(store: store, disabled: false)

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
        let hasSelection = !(store.roll?.selected.isEmpty ?? true)
        let exportScope = store.exportTargets()
        let convertScope = hasSelection ? (store.roll?.selected ?? []) : (store.roll?.shown ?? [])

        Button {
            let clockwise = NSEvent.modifierFlags.contains(.option)
            store.rotateSelection(clockwise: clockwise)
        } label: {
            Label("Rotate Left", systemImage: "rotate.left")
        }
        .disabled(!hasSelection)
        .help("Rotate Left (⌘[) · Option-click to Rotate Right (⌘])")

        ExportMenu(store: store, disabled: exportScope.isEmpty)

        Menu {
            Button("Select All (⌘A)") { store.selectAllShown() }
                .disabled(store.roll?.shown.isEmpty ?? true)
            Button("Copy Settings (⌘C)") { store.copySettings() }
                .disabled((store.roll?.selected.count ?? 0) != 1)
            Button("Paste Settings (⌘V)") { store.pasteSettings() }
                .disabled(!(store.roll?.has_clipboard ?? false) || !hasSelection)
            Divider()
            Button("Convert…") { store.openConvertFor(convertScope) }
                .disabled(convertScope.isEmpty)
            Button("Detect Frame") { store.detectFrames(convertScope) }
                .disabled(convertScope.isEmpty)
            Button("Contact Sheet") { store.makeContactSheet() }
                .disabled(exportScope.isEmpty)
            Divider()
            Button("Film & Roll…") { store.showFilmSheet = true }
            Toggle("Show Negatives (N)", isOn: Binding(
                get: { store.showNegatives },
                set: { _ in store.toggleShowNegatives() }
            ))
            Button("Keyboard Shortcuts (?)") { store.showShortcuts = true }
            Divider()
            Button("Open Photos/Folder… (⌘O)") { store.openPanel() }
        } label: {
            Label("More", systemImage: "ellipsis")
        }
        .menuIndicator(.hidden)
    }
}

// MARK: - Shared Export menu

private struct ExportMenu: View {
    @Bindable var store: EditorStore
    let disabled: Bool

    var body: some View {
        Menu {
            Section("Quick Export") {
                ForEach(quickExportPresets, id: \.name) { preset in
                    Button {
                        runQuickExport(preset)
                    } label: {
                        Text("\(presetFormatTag(preset.export))  /  \(preset.name)")
                    }
                }
            }
            Divider()
            Button(store.hasOpenFrame ? "Export…" : "\(store.roll?.export_label ?? "Export")…") {
                store.openExportDialog()
            }
        } label: {
            Label("Export", systemImage: "square.and.arrow.up.on.square")
        }
        .menuIndicator(.hidden)
        .disabled(disabled)
        .help("Quick Export or Export… (⌘E)")
    }

    private var quickExportPresets: [WireExportPreset] {
        store.presets.builtin_export_presets + (store.roll?.defaults.presets ?? [])
    }

    private func presetFormatTag(_ ex: WireExportSettings) -> String {
        ex.format == "Tiff" ? "tif" : "jpg"
    }

    private func runQuickExport(_ preset: WireExportPreset) {
        let targets = store.exportTargets()
        guard !targets.isEmpty else { return }
        let base = store.roll?.defaults.export ?? store.editor?.defaults.export ?? WireExportSettings()
        var ex = preset.export
        ex.placement = base.placement
        ex.subfolder = base.subfolder
        ex.output_dir = base.output_dir
        ex.sharpening = base.sharpening
        store.confirmExport(targets: targets, settings: ex)
    }
}

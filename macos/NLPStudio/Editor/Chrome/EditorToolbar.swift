import SwiftUI

/// Native macOS 26 unified Liquid Glass toolbar matching the approved
/// Pixelmator Pro prototype: filmstrip/open + zoom pill leading, the tool
/// rail centred, compare/flag/export + prominent Inspector trailing.
struct EditorToolbarContent: ToolbarContent {
    @Bindable var store: EditorStore

    private static let tools: [EditorTool] = [.adjust, .whiteBalance, .crop, .heal, .burn]

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            Button {
                withAnimation(EditorAnimation.panelSpring) { store.showFilmstrip.toggle() }
            } label: {
                Label("Filmstrip", systemImage: "sidebar.left")
            }
            .disabled((store.roll?.frames.count ?? 0) <= 1)
            .help("Toggle Filmstrip (F)")

            Button {
                store.openPanel()
            } label: {
                Label("Open", systemImage: "folder")
            }
            .help("Open Scan or Photo (⌘O)")
        }

        ToolbarSpacer(.fixed, placement: .navigation)

        ToolbarItem(placement: .navigation) {
            HStack(spacing: Spacing.xs) {
                Button {
                    store.setZoom(store.zoom / 1.25, animated: true)
                } label: {
                    Image(systemName: "minus")
                        .appText(.zoomStepSymbol)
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
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, Spacing.xs)
            .help("Zoom \(Int(store.zoom * 100))% (100% = Fit)")
        }

        ToolbarItem(placement: .principal) {
            HStack(spacing: Spacing.xs) {
                ForEach(Array(Self.tools.enumerated()), id: \.offset) { _, tool in
                    Button {
                        selectTool(tool)
                    } label: {
                        Image(systemName: Self.symbol(for: tool))
                    }
                    .buttonStyle(PixelmatorToolButtonStyle(
                        isActive: store.activeTool == tool,
                        diameter: EditorMetrics.compactToolButtonDiameter
                    ))
                    .help("\(Self.title(for: tool)) (\(Self.shortcut(for: tool)))")
                }
            }
            .padding(.horizontal, Spacing.xs)
        }

        ToolbarItemGroup(placement: .primaryAction) {
            Button {
                withAnimation(EditorAnimation.panelSpring) { store.showInspector.toggle() }
            } label: {
                Label("Inspector", systemImage: "slider.horizontal.3")
            }
            .buttonStyle(.borderedProminent)
            .tint((store.hasOpenFrame && store.showInspector) ? EditorColor.accent : EditorColor.foregroundSecondary)
            .disabled(!store.hasOpenFrame)
            .help("Toggle Color Adjustments")

            Button {
                withAnimation(EditorAnimation.controlSpring) {
                    store.showSplit.toggle()
                    if store.showSplit { store.showBefore = false }
                }
            } label: {
                Label("Split View", systemImage: "rectangle.split.2x1")
            }
            .disabled(!store.hasOpenFrame)
            .help("Split Before/After (⇧B)")

            Button {
                store.toggleClipping()
            } label: {
                Label("Clipping", systemImage: "exclamationmark.triangle")
            }
            .disabled(!store.hasOpenFrame)
            .help("Show Clipping (J)")

            Button {
                store.toggleFlag()
            } label: {
                Label("Pick", systemImage: store.editor?.frame.flag == .pick ? "flag.fill" : "flag")
            }
            .disabled(!store.hasOpenFrame)
            .help("Pick Frame (P)")

            Button {
                let clockwise = NSEvent.modifierFlags.contains(.option)
                store.rotate(clockwise: clockwise)
            } label: {
                Label("Rotate Left", systemImage: "rotate.left")
            }
            .disabled(!store.hasOpenFrame)
            .help("Rotate Left (⌘[) · Option-click to Rotate Right (⌘])")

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
                Button("Export…") {
                    store.openExportDialog()
                }
            } label: {
                Label("Export", systemImage: "square.and.arrow.up.on.square")
            }
            .menuIndicator(.hidden)
            .disabled(!store.hasOpenFrame)
            .help("Quick Export or Export… (⌘E)")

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
                Button("Film & Roll…") { store.openRollDialog() }
                Toggle("Show Print Curves", isOn: $store.showPrintCurves)
                Toggle("Show Info Overlay (I)", isOn: $store.showInfo)
                Divider()
                Button("Keyboard Shortcuts (?)") { store.showShortcuts = true }
                Button("Re-convert…") { store.openConvertDialog() }
                Button("Unconvert") { store.unconvert() }
                    .disabled(!store.isConverted)
                Divider()
                Button("Open Scan/Folder… (⌘O)") { store.openPanel() }
            } label: {
                Label("More", systemImage: "ellipsis")
            }
            .menuIndicator(.hidden)
        }
    }

    private var quickExportPresets: [WireExportPreset] {
        store.presets.builtin_export_presets + (store.roll?.defaults.presets ?? [])
    }

    private func presetFormatTag(_ ex: WireExportSettings) -> String {
        ex.format == "Tiff" ? "tif" : "jpg"
    }

    private func runQuickExport(_ preset: WireExportPreset) {
        guard let idx = store.activeIndex else { return }
        let base = store.roll?.defaults.export ?? store.editor?.defaults.export ?? WireExportSettings()
        var ex = preset.export
        ex.placement = base.placement
        ex.subfolder = base.subfolder
        ex.output_dir = base.output_dir
        ex.sharpening = base.sharpening
        store.confirmExport(targets: [idx], settings: ex)
    }

    private func selectTool(_ tool: EditorTool) {
        withAnimation(EditorAnimation.controlSpring) {
            let newTool = (store.activeTool == tool && tool != .adjust) ? EditorTool.adjust : tool
            store.activeTool = newTool
            if newTool != .adjust {
                store.showBefore = false
                store.showSplit = false
            }
        }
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
        case .adjust: "Adjust"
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

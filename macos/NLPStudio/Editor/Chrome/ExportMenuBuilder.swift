import AppKit

@MainActor
struct ExportMenuBuilder {
    let store: EditorStore
    let anchorView: NSView?

    func build() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false

        let shareItem = ClosureMenuItem(title: "Share…") { [store, anchorView] in
            store.shareExport(anchor: anchorView)
        }
        menu.addItem(shareItem)
        menu.addItem(.separator())

        menu.addItem(.sectionHeader(title: "Quick Export"))
        for preset in quickExportPresets {
            let item = ClosureMenuItem(title: preset.name) { [store] in
                Self.runQuickExport(preset, store: store)
            }
            item.attributedTitle = presetTitle(preset)
            menu.addItem(item)
        }

        menu.addItem(.separator())
        let exportTitle = store.hasOpenFrame
            ? "Export…"
            : "\(store.roll?.export_label ?? "Export")…"
        menu.addItem(ClosureMenuItem(title: exportTitle) { [store] in
            store.openExportDialog()
        })
        return menu
    }

    private var quickExportPresets: [WireExportPreset] {
        store.presets.builtin_export_presets + (store.roll?.defaults.presets ?? [])
    }

    private func presetTitle(_ preset: WireExportPreset) -> NSAttributedString {
        let tag = preset.export.format == "Tiff" ? "tif" : "jpg"
        let base = NSFont.menuFont(ofSize: 0)
        let bold = NSFontManager.shared.convert(base, toHaveTrait: .boldFontMask)
        let title = NSMutableAttributedString()
        title.append(NSAttributedString(
            string: tag,
            attributes: [.font: bold, .foregroundColor: NSColor.labelColor]))
        title.append(NSAttributedString(
            string: " / \(preset.name)",
            attributes: [.font: base, .foregroundColor: NSColor.secondaryLabelColor]))
        return title
    }

    private static func runQuickExport(_ preset: WireExportPreset, store: EditorStore) {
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

import AppKit
import SwiftUI

/// Toolbar Export button backed by an AppKit menu so the macOS share
/// services keep their real app icons (`NSMenuItem.image`); SwiftUI `Menu`
/// drops custom `NSImage` icons from its button labels.
struct ExportMenuButton: View {
    @Bindable var store: EditorStore
    let disabled: Bool
    @State private var anchorView: NSView?

    var body: some View {
        Button(action: presentMenu) {
            Label("Export", systemImage: "square.and.arrow.up.on.square")
        }
        .disabled(disabled)
        .help("Share, Quick Export or Export… (⌘E)")
        .background(ExportMenuAnchor { anchorView = $0 })
    }

    private func presentMenu() {
        let menu = ExportMenuBuilder(store: store).build()
        guard let anchorView, let window = anchorView.window else {
            menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
            return
        }
        let rectInWindow = anchorView.convert(anchorView.bounds, to: nil)
        let rectOnScreen = window.convertToScreen(rectInWindow)
        let point = NSPoint(x: rectOnScreen.minX, y: rectOnScreen.minY - 6)
        menu.popUp(positioning: nil, at: point, in: nil)
    }
}

@MainActor
struct ExportMenuBuilder {
    let store: EditorStore

    func build() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false

        let services = ExportShareServices.all
        for service in services {
            let title = service.title
            let item = ClosureMenuItem(title: title) { [store] in
                store.shareExport(serviceTitle: title)
            }
            item.image = service.image
            if #available(macOS 27.0, *) {
                // macOS 27 hides non-symbol menu item images by default.
                item.preferredImageVisibility = .visible
            }
            menu.addItem(item)
        }
        if !services.isEmpty {
            menu.addItem(.separator())
        }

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

@MainActor
private final class ClosureMenuItem: NSMenuItem {
    private var handler: (() -> Void)?

    convenience init(title: String, handler: @escaping () -> Void) {
        self.init(title: title, action: nil, keyEquivalent: "")
        self.handler = handler
        target = self
        action = #selector(fire)
    }

    @objc private func fire() {
        handler?()
    }
}

/// Invisible view marking where the Export button sits, to anchor the menu.
private struct ExportMenuAnchor: NSViewRepresentable {
    let onResolve: (NSView) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = AnchorView()
        DispatchQueue.main.async { onResolve(view) }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}

    private final class AnchorView: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

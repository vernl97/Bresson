import AppKit
import SwiftUI

// Xcode SwiftUI previews for the editor chrome: shell, toolbar, document
// tabs, filmstrip, export button, canvas, and canvas HUD. Every helper is
// file-private so this preview file adds no app symbols.

@MainActor
private enum EditorChromePreviewFixtures {
    static func editorStore(
        tool: EditorTool = .adjust,
        converted: Bool = true,
        showFilmstrip: Bool = false,
        showBefore: Bool = false,
        showSplit: Bool = false,
        showInfo: Bool = false,
        splitPosition: Double = 0.5
    ) -> EditorStore {
        let store = PreviewFixtures.editorStore(converted: converted)
        store.activeTool = tool
        store.showFilmstrip = showFilmstrip
        store.showBefore = showBefore
        store.showSplit = showSplit
        store.showInfo = showInfo
        store.splitPosition = splitPosition
        switch tool {
        case .crop:
            store.cropState.insets = [8, 10, 6, 9]
            store.cropState.angle = 1.5
            store.cropState.aspect = "Free"
            store.cropState.gridMode = .always
        case .heal:
            store.healState.mode = "Heal"
            store.healState.selectedIndex = 0
        case .burn:
            store.burnState.mode = .burn
            store.burnState.showOverlay = true
        case .adjust, .whiteBalance:
            break
        }
        return store
    }

    static func rollStore() -> EditorStore {
        let store = PreviewFixtures.rollStore()
        if var roll = store.roll {
            roll.exposure_note = 1.2
            store.roll = roll
        }
        return store
    }

    /// Editor with the active tool's sample marks cleared so the HUD shows
    /// its first-use hint pill above the contextual tool bar.
    static func hudStore(tool: EditorTool) -> EditorStore {
        let store = editorStore(tool: tool)
        switch tool {
        case .heal:
            store.settings.heal = []
            store.healState.selectedIndex = nil
        case .burn:
            store.settings.burn = []
            store.burnState.showOverlay = true
        case .crop:
            store.cropState.insets = [0, 0, 0, 0]
            store.cropState.levelArmed = true
        case .whiteBalance:
            store.pickingFilmBase = true
        case .adjust:
            break
        }
        return store
    }
}

/// Standalone host for `EditorToolbarContent`, which is `ToolbarContent`
/// rather than `View`, over a dark canvas placeholder.
@MainActor
private struct EditorChromeToolbarPreviewHost: View {
    let store: EditorStore

    var body: some View {
        NavigationStack {
            ZStack {
                EditorColor.canvas.ignoresSafeArea()
                Image(systemName: "photo")
                    .appText(.panelSymbol)
                    .foregroundStyle(EditorColor.foregroundTertiary)
            }
            .navigationTitle(store.frameTitle)
            .navigationSubtitle(store.frameSubtitle)
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                EditorToolbarContent(store: store)
            }
            .toolbarBackground(.regularMaterial, for: .windowToolbar)
            .toolbarBackgroundVisibility(.visible, for: .windowToolbar)
            .toolbarColorScheme(.dark, for: .windowToolbar)
        }
        .frame(width: 1080, height: 120)
        .preferredColorScheme(.dark)
    }
}

/// Canvas HUD composited over the generated fixture photo.
@MainActor
private struct EditorChromeHudPreview: View {
    let store: EditorStore

    var body: some View {
        ZStack {
            if let image = store.cpuPreviewImage {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
            }
            CanvasHudOverlay(store: store)
        }
        .frame(width: 720, height: 480)
        .clipped()
        .preferredColorScheme(.dark)
    }
}

// MARK: - EditorShellView

#Preview("Editor Shell — Adjust") {
    EditorShellView(store: EditorChromePreviewFixtures.editorStore())
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

#Preview("Editor Shell — Filmstrip Shown") {
    EditorShellView(store: EditorChromePreviewFixtures.editorStore(showFilmstrip: true))
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

#Preview("Editor Shell — Crop Tool") {
    EditorShellView(store: EditorChromePreviewFixtures.editorStore(tool: .crop))
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

#Preview("Editor Shell — Unconverted") {
    EditorShellView(store: EditorChromePreviewFixtures.editorStore(converted: false))
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

#Preview("Editor Shell — Tabbed Documents") {
    EditorShellView(store: PreviewFixtures.tabbedStore())
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

#Preview("Editor Shell — Roll Grid") {
    EditorShellView(store: EditorChromePreviewFixtures.rollStore())
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

#Preview("Editor Shell — Welcome") {
    EditorShellView(store: PreviewFixtures.welcomeStore())
        .frame(width: 1180, height: 760)
        .preferredColorScheme(.dark)
}

// MARK: - EditorToolbarContent

#Preview("Editor Toolbar — Editor") {
    EditorChromeToolbarPreviewHost(store: PreviewFixtures.editorStore())
}

#Preview("Editor Toolbar — Roll") {
    EditorChromeToolbarPreviewHost(store: PreviewFixtures.rollStore())
}

// MARK: - DocumentTabsView

#Preview("Document Tabs — Three Files") {
    DocumentTabsView(store: PreviewFixtures.tabbedStore())
        .previewCanvas(width: 620, height: 44)
}

// MARK: - FilmstripView

#Preview("Filmstrip — Frame List") {
    FilmstripView(store: PreviewFixtures.editorStore())
        .previewCanvas(width: 170, height: 700)
}

// MARK: - ExportMenuButton

#Preview("Export Button — Enabled") {
    ExportMenuButton(store: PreviewFixtures.editorStore(), disabled: false)
        .padding(Spacing.l)
        .previewCanvas(width: 180, height: 68)
}

#Preview("Export Button — Disabled") {
    ExportMenuButton(store: PreviewFixtures.editorStore(), disabled: true)
        .padding(Spacing.l)
        .previewCanvas(width: 180, height: 68)
}

// MARK: - EditorCanvasView

#Preview("Editor Canvas — Adjust") {
    EditorCanvasView(store: EditorChromePreviewFixtures.editorStore())
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Crop Tool") {
    EditorCanvasView(store: EditorChromePreviewFixtures.editorStore(tool: .crop))
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Heal Tool") {
    EditorCanvasView(store: EditorChromePreviewFixtures.editorStore(tool: .heal))
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Burn Tool") {
    EditorCanvasView(store: EditorChromePreviewFixtures.editorStore(tool: .burn))
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Split View") {
    EditorCanvasView(
        store: EditorChromePreviewFixtures.editorStore(showSplit: true, splitPosition: 0.42))
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Before") {
    EditorCanvasView(store: EditorChromePreviewFixtures.editorStore(showBefore: true))
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Loading") {
    EditorCanvasView(store: PreviewFixtures.editorStateStore(loading: true))
        .previewCanvas(width: 1040, height: 700)
}

#Preview("Editor Canvas — Error") {
    EditorCanvasView(store: PreviewFixtures.editorStateStore(error: "Could not decode scan"))
        .previewCanvas(width: 1040, height: 700)
}

// MARK: - CanvasHudOverlay

#Preview("Canvas HUD — Info & Before") {
    EditorChromeHudPreview(
        store: EditorChromePreviewFixtures.editorStore(showBefore: true, showInfo: true))
}

#Preview("Canvas HUD — Heal Tool") {
    EditorChromeHudPreview(store: EditorChromePreviewFixtures.hudStore(tool: .heal))
}

#Preview("Canvas HUD — Burn Tool") {
    EditorChromeHudPreview(store: EditorChromePreviewFixtures.hudStore(tool: .burn))
}

#Preview("Canvas HUD — Crop Level") {
    EditorChromeHudPreview(store: EditorChromePreviewFixtures.hudStore(tool: .crop))
}

#Preview("Canvas HUD — White Balance Pick") {
    EditorChromeHudPreview(store: EditorChromePreviewFixtures.hudStore(tool: .whiteBalance))
}

import AppKit
import SwiftUI

/// Flushes the Rust session (pending saves) when the app terminates.
private final class AppTerminationDelegate: NSObject, NSApplicationDelegate {
    // Only touched on the main thread (App init and termination callback).
    nonisolated(unsafe) static weak var store: EditorStore?

    func applicationWillTerminate(_ notification: Notification) {
        AppTerminationDelegate.store?.flushAndClose()
    }
}

/// Bresson (NLP Studio) entry point. A CLI path argument, when present,
/// is handed to the store so the release binary can open a folder/file
/// directly (`nlp_studio [folder]`), mirroring the egui binary.
@main
struct NLPStudioApp: App {
    @State private var store: EditorStore
    @NSApplicationDelegateAdaptor private var terminationDelegate: AppTerminationDelegate

    init() {
        NSApplication.shared.setActivationPolicy(.regular)
        NSApplication.shared.activate(ignoringOtherApps: true)
        let store = EditorStore(
            openPath: CommandLine.arguments.dropFirst().first)
        AppTerminationDelegate.store = store
        _store = State(initialValue: store)
    }

    var body: some Scene {
        WindowGroup {
            EditorShellView(store: store)
                .preferredColorScheme(.dark)
                .frame(minWidth: 1080, minHeight: 680)
                .navigationTitle(store.frameTitle)
                .navigationSubtitle(store.frameSubtitle)
                .toolbarTitleDisplayMode(.inline)
                .toolbar {
                    EditorToolbarContent(store: store)
                }
                // Pixelmator's chrome is a flat near-black bar, not the
                // system's translucent toolbar material.
                .toolbarBackground(EditorColor.toolbarBackground, for: .windowToolbar)
                .toolbarBackgroundVisibility(.visible, for: .windowToolbar)
        }
        .windowToolbarStyle(.unified(showsTitle: true))
        .defaultSize(width: 1380, height: 860)
        .commands {
            EditorCommands(store: store)
        }
    }
}

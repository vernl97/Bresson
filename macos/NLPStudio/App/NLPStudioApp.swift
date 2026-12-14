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
                .frame(
                    minWidth: store.isWelcome ? 780 : 1080,
                    minHeight: store.isWelcome ? 440 : 680
                )
                .navigationTitle(store.isWelcome ? "" : store.frameTitle)
                .navigationSubtitle(store.isWelcome ? "" : store.frameSubtitle)
                .toolbarTitleDisplayMode(.inline)
                .toolbar {
                    EditorToolbarContent(store: store)
                }
                // Dark frosted glass bar behind the toolbar, like the
                // glass side panels. The backdrop must be explicit: with
                // no toolbar background each item group adapts to the
                // content beneath it (pale over a bright photo, black
                // over the inspector) instead of staying dark glass.
                // The welcome card is its own full-window composition.
                .toolbarBackground(.regularMaterial, for: .windowToolbar)
                .toolbarBackgroundVisibility(store.isWelcome ? .hidden : .visible, for: .windowToolbar)
                .toolbarColorScheme(.dark, for: .windowToolbar)
        }
        .windowToolbarStyle(.unified(showsTitle: true))
        .defaultSize(
            width: store.isWelcome ? 780 : 1380,
            height: store.isWelcome ? 440 : 860
        )
        .defaultPosition(.center)
        .restorationBehavior(.disabled)
        .commands {
            EditorCommands(store: store)
        }
    }
}

import AppKit
import SwiftUI

/// Confirms before quitting and flushes the Rust session (pending saves)
/// when the app terminates.
private final class AppTerminationDelegate: NSObject, NSApplicationDelegate {
    // Only touched on the main thread (App init and termination callback).
    nonisolated(unsafe) static weak var store: EditorStore?

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Are you sure you want to quit?"
        alert.informativeText = "Any pending changes will be saved before quitting."
        alert.addButton(withTitle: "Quit")
        let cancel = alert.addButton(withTitle: "Cancel")
        cancel.keyEquivalent = "\u{1b}"
        return alert.runModal() == .alertFirstButtonReturn ? .terminateNow : .terminateCancel
    }

    func applicationWillTerminate(_ notification: Notification) {
        AppTerminationDelegate.store?.flushAndClose()
    }
}

/// Bresson (NLP Studio) entry point. A CLI path argument, when present,
/// is handed to the store so the app can open a folder/file directly
/// (`nlp_studio [folder]`), matching the headless CLI.
@main
struct NLPStudioApp: App {
    @State private var store: EditorStore
    @NSApplicationDelegateAdaptor private var terminationDelegate: AppTerminationDelegate
    /// Captured at launch so the scene body does not observe `isWelcome`.
    private let initialWelcome: Bool

    init() {
        NSApplication.shared.setActivationPolicy(.regular)
        NSApplication.shared.activate()
        let store = EditorStore(
            openPath: CommandLine.arguments.dropFirst().first)
        AppTerminationDelegate.store = store
        initialWelcome = store.isWelcome
        _store = State(initialValue: store)
    }

    var body: some Scene {
        WindowGroup {
            EditorRootView(store: store)
        }
        .windowToolbarStyle(.unified(showsTitle: true))
        .defaultSize(
            width: initialWelcome ? 780 : 1380,
            height: initialWelcome ? 440 : 860
        )
        .defaultPosition(.center)
        .restorationBehavior(.disabled)
        .commands {
            EditorCommands(store: store)
        }
    }
}

/// Applies the window chrome from a scoped observation body, computing the
/// title/subtitle once per update and away from the scene builder.
private struct EditorRootView: View {
    @Bindable var store: EditorStore

    var body: some View {
        let isWelcome = store.isWelcome
        EditorShellView(store: store)
            .preferredColorScheme(.dark)
            .frame(
                minWidth: isWelcome ? 780 : 1080,
                minHeight: isWelcome ? 440 : 680
            )
            .navigationTitle(isWelcome ? "" : store.frameTitle)
            .navigationSubtitle(isWelcome ? "" : store.frameSubtitle)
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
            .toolbarBackgroundVisibility(isWelcome ? .hidden : .visible, for: .windowToolbar)
            .toolbarColorScheme(.dark, for: .windowToolbar)
    }
}

import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Top-level editor workspace: full-bleed canvas with a floating Liquid
/// Glass inspector on the right, the collapsible filmstrip along the
/// bottom, toast overlay, drag-and-drop opening, the native sheets, and
/// the exposure-variance alert. Single-key shortcuts are installed for
/// the lifetime of this view via `EditorKeyHandler`.
struct EditorShellView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var keyHandler: EditorKeyHandler?

    var body: some View {
        VStack(spacing: 0) {
            if store.isTabbedDocuments {
                DocumentTabsView(store: store)
            }

            if store.hasOpenFrame {
                ZStack {
                    EditorCanvasView(store: store)
                        .ignoresSafeArea(.container, edges: store.isTabbedDocuments ? [] : .top)

                    if store.isFilmstripVisible {
                        FilmstripView(store: store)
                            .padding(.top, Spacing.s)
                            .padding(.bottom, Spacing.s)
                            .padding(.leading, Spacing.s)
                            .transition(reduceMotion
                                ? AnyTransition.opacity
                                : .move(edge: .leading).combined(with: .opacity))
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                    }

                    // Kept in the hierarchy and slid with an offset rather
                    // than removed: a glass panel removed through a
                    // transition vanishes without animating on hide.
                    InspectorContainerView(store: store)
                        .padding(.top, Spacing.s)
                        .padding(.bottom, Spacing.s)
                        .padding(.trailing, Spacing.s)
                        .offset(x: reduceMotion || store.showInspector
                            ? 0 : EditorMetrics.inspectorWidth + Spacing.s * 2)
                        .opacity(store.showInspector ? 1 : 0)
                        .allowsHitTesting(store.showInspector)
                        .accessibilityHidden(!store.showInspector)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(EditorColor.canvas)
            } else if store.hasOpenRoll {
                RollGridView(store: store)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                WelcomeView(store: store)
                    .ignoresSafeArea(.container, edges: .top)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(store.isWelcome ? Color.clear : EditorColor.canvas)
        .background { WindowConfigurator(isWelcome: store.isWelcome) }
        .background { EditorSheetHost(store: store) }
        .overlay {
            // Isolated so toast changes never re-evaluate the editor shell.
            ToastHostView(store: store)
        }
        .animation(EditorAnimation.panelSpring, value: store.hasOpenFrame)
        .animation(EditorAnimation.panelSpring, value: store.hasOpenRoll)
        .animation(EditorAnimation.panelSpring, value: store.showInspector)
        .animation(EditorAnimation.panelSpring, value: store.showFilmstrip)
        .onDrop(of: [.fileURL], isTargeted: nil) { providers in
            handleDrop(providers)
        }
        .onAppear {
            if keyHandler == nil { keyHandler = EditorKeyHandler(store: store) }
            keyHandler?.install()
        }
        .onDisappear { keyHandler?.uninstall() }
        .accessibilityIdentifier("editor-shell")
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        guard !providers.isEmpty else { return false }
        let boxes = providers.map(SendableItemProvider.init)
        Task { @MainActor in
            let urls: [URL] = await withTaskGroup(of: URL?.self) { group in
                for box in boxes {
                    group.addTask {
                        await withCheckedContinuation { continuation in
                            _ = box.provider.loadObject(ofClass: URL.self) { url, _ in
                                continuation.resume(returning: url)
                            }
                        }
                    }
                }
                var collected: [URL] = []
                for await url in group {
                    if let url { collected.append(url) }
                }
                return collected
            }
            if !urls.isEmpty { store.openPaths(urls) }
        }
        return true
    }
}

/// Observes only `toastItems` so overlay churn stays off the shell body.
private struct ToastHostView: View {
    @Bindable var store: EditorStore

    var body: some View {
        let items = store.toastItems
        ToastOverlay(
            toasts: items,
            placement: .topCenter,
            onDismiss: { item in
                store.dismissToast(item)
            },
            onRevealInFinder: { item in
                revealInFinder(item)
            })
        .allowsHitTesting(!items.isEmpty)
        .task(id: items) {
            await dismissExpired(items)
        }
    }

    /// Sleep until the earliest deadline, then clear everything that expired.
    private func dismissExpired(_ items: [ToastItem]) async {
        guard let next = items.map(\.expiresAt).min() else { return }
        let delay = next.timeIntervalSinceNow
        if delay > 0 {
            do {
                try await Task.sleep(for: .seconds(delay))
            } catch {
                return
            }
        }
        guard !Task.isCancelled else { return }
        let now = Date()
        for item in items where item.expiresAt <= now {
            store.dismissToast(item)
        }
    }

    /// `ToastItem` carries no path; the matching wire toast's `reveal`
    /// holds the exported file's path (its `message` wins when present).
    private func revealInFinder(_ item: ToastItem) {
        let path = item.message
            ?? store.roll?.toasts.first { $0.text == item.title && $0.error == item.isError }?.reveal
        guard let path, !path.isEmpty else { return }
        NSWorkspace.shared.activateFileViewerSelecting(
            [URL(fileURLWithPath: path)])
    }
}

/// Observes only the modal/sheet flags so dialog churn stays off the shell.
private struct EditorSheetHost: View {
    @Bindable var store: EditorStore

    var body: some View {
        let convertOpen = store.convertDialogOpen
        let exportOpen = store.exportDialogOpen
        let exposurePrompt = store.exposurePrompt
        let filmSheetOpen = store.showFilmSheet
        let shortcutsOpen = store.showShortcutsSheet

        Color.clear
            .allowsHitTesting(false)
            .sheet(
                isPresented: Binding(
                    get: { convertOpen },
                    set: { if !$0 { store.dismissConvertDialog() } })
            ) {
                ConvertSheetView(store: store)
            }
            .sheet(
                isPresented: Binding(
                    get: { exportOpen },
                    set: { if !$0 { store.dismissExportDialog() } })
            ) {
                ExportSheetView(store: store)
            }
            .sheet(
                isPresented: Binding(
                    get: { filmSheetOpen },
                    set: { if !$0 { store.dismissFilmSheet() } })
            ) {
                FilmRollSheetView(store: store)
            }
            .sheet(
                isPresented: Binding(
                    get: { shortcutsOpen },
                    set: { store.showShortcutsSheet = $0 })
            ) {
                ShortcutsSheetView(store: store)
            }
            .alert(
                "Large exposure variance detected",
                isPresented: Binding(
                    get: { exposurePrompt != nil },
                    set: { if !$0 { store.dismissExposurePrompt() } })
            ) {
                Button("Continue without exposure data") { store.continueExposureVariance() }
                Button("Cancel", role: .cancel) { store.dismissExposurePrompt() }
            } message: {
                Text("The exposure metadata of these frames differs by up to \(exposurePrompt?.spread ?? 0.0, format: .number.precision(.fractionLength(1))) EV. This happens when exposure wasn't fixed during digital capture, or when other tools overwrote the scans' EXIF exposure data.\n\nYou can continue without adjusting for exposure, but the results may not be as accurate.")
            }
            .task(id: store.filmDialogPending) {
                guard store.filmDialogPending else { return }
                // Let the newly opened roll view lay out and draw before the
                // sheet takes over; presenting in the same update leaves the
                // old screen frozen behind the sheet.
                try? await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled, store.filmDialogPending, !store.showFilmSheet else { return }
                store.showFilmSheet = true
            }
    }
}

/// Lets `NSItemProvider` cross into the drop task group; `NSItemProvider`
/// is documented to be safe to call from any thread for `loadObject`.
private struct SendableItemProvider: @unchecked Sendable {
    let provider: NSItemProvider
}

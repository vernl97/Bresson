import SwiftUI

/// Native macOS sheet for the current frame's `WireFilmMetadata` plus the
/// roll-analysis controls. Field edits are debounced through
/// `store.updateMetadata(_:)`; Done flushes them and copies the details to
/// the other frames of the roll (or folder).
struct FilmRollSheetView: View {
    @Bindable var store: EditorStore
    @State private var metadata: WireFilmMetadata
    @State private var lastCommitted: WireFilmMetadata

    private let labelWidth: CGFloat = 118

    init(store: EditorStore) {
        self.store = store
        let initial = Self.initialMetadata(for: store)
        _metadata = State(initialValue: initial)
        _lastCommitted = State(initialValue: initial)
    }

    private static func initialMetadata(for store: EditorStore) -> WireFilmMetadata {
        if let metadata = store.editor?.frame.metadata { return metadata }
        if let roll = store.roll {
            if let active = roll.active, roll.frames.indices.contains(active) {
                return roll.frames[active].metadata
            }
            if let first = roll.frames.first { return first.metadata }
            if let info = roll.roll_info { return info.metadata }
        }
        return WireFilmMetadata()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            Text("Film & roll")
                .appText(.panelTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)
            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    filmFields
                    rollAnalysisSection
                }
            }
            .frame(maxHeight: 520)
            HStack(spacing: Spacing.m) {
                Spacer(minLength: 0)
                Button("Done") {
                    flushMetadata()
                    if frameCount > 1 {
                        store.applyMetadataToRoll()
                    }
                    store.dismissFilmSheet()
                }
                .buttonStyle(PixelmatorPrimaryButtonStyle())
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(Spacing.xl)
        .frame(width: 430)
        .task(id: metadata) {
            let snapshot = metadata
            guard snapshot != lastCommitted else { return }
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            commitMetadata(snapshot)
        }
        .onExitCommand {
            flushMetadata()
            store.dismissFilmSheet()
        }
        .onDisappear {
            flushMetadata()
            store.dismissFilmSheet()
        }
        .accessibilityIdentifier("film-roll-sheet")
    }

    private func commitMetadata(_ snapshot: WireFilmMetadata) {
        guard snapshot != lastCommitted else { return }
        lastCommitted = snapshot
        store.updateMetadata(snapshot)
    }

    private func flushMetadata() {
        commitMetadata(metadata)
    }

    private var frameCount: Int {
        store.roll?.frames.count ?? 0
    }

    // MARK: - Film and capture fields

    @ViewBuilder
    private var filmFields: some View {
        formRow("Film stock") {
            filmStockField
        }
        formRow("ISO") {
            textField($metadata.film_iso, label: "ISO", placeholder: "400")
        }
        formRow("Shot at ISO") {
            textField($metadata.shot_at_iso, label: "Shot at ISO", placeholder: "800 push")
        }
        formRow("Developer") {
            textField($metadata.developer, label: "Developer", placeholder: "C-41")
        }
        Text("Camera")
            .appText(.cardTitle)
            .foregroundStyle(EditorColor.foregroundSecondary)
            .padding(.top, Spacing.xs)
        formRow("Camera Make") {
            textField($metadata.camera_make, label: "Camera make", placeholder: "Nikon")
        }
        formRow("Model") {
            textField($metadata.camera_model, label: "Camera model", placeholder: "FM2")
        }
        formRow("Lens") {
            textField($metadata.lens, label: "Lens", placeholder: "50mm f/1.8")
        }
        formRow("Shutter") {
            textField($metadata.shutter_speed, label: "Shutter speed", placeholder: "1/125")
        }
        formRow("Aperture") {
            textField($metadata.aperture, label: "Aperture", placeholder: "f/8")
        }
        formRow("Notes") {
            textField($metadata.development_notes, label: "Notes")
        }
    }

    // MARK: - Roll analysis (only for frames that belong to a roll)

    @ViewBuilder
    private var rollAnalysisSection: some View {
        if store.editor?.has_roll == true {
            Text("Roll Analysis")
                .appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .padding(.top, Spacing.xs)
            PixelmatorToggle("Use roll analysis", isOn: $store.rollAnalysisEnabled)
            if store.settings.use_roll {
                formRow("Roll process") {
                    PixelmatorPicker(
                        selection: $store.rollAnalysisMode,
                        options: Self.rollModes,
                        accessibilityLabel: "Roll process"
                    )
                }
            }
        }
    }

    // MARK: - Helpers

    /// Free-text stock field with a dropdown of the bundled films. Typing a
    /// custom name filters the list; choosing a bundled film also selects its
    /// crosstalk matrix in the session.
    private var filmStockField: some View {
        HStack(spacing: Spacing.xs) {
            textField($metadata.film_stock, label: "Film stock", placeholder: "Portra 400")
            Menu {
                let names = matchingStocks
                if names.isEmpty {
                    Text("No matching films")
                } else {
                    ForEach(names, id: \.self) { name in
                        Button(name) { metadata.film_stock = name }
                    }
                }
            } label: {
                Image(systemName: "chevron.down")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(EditorColor.foregroundSecondary)
                    .frame(width: EditorMetrics.controlHeight, height: EditorMetrics.controlHeight)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("Choose a bundled film stock")
            .accessibilityLabel("Choose film stock")
            .accessibilityIdentifier("film-stock-menu")
        }
    }

    private var matchingStocks: [String] {
        let names = store.presets.film_stocks.map(\.value)
        let query = metadata.film_stock.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let isBundled = names.contains { $0.lowercased() == query }
        guard !query.isEmpty, !isBundled else { return names }
        return names.filter { $0.lowercased().contains(query) }
    }

    private func textField(
        _ binding: Binding<String>, label: String, placeholder: String = ""
    ) -> some View {
        TextField(label, text: binding, prompt: placeholder.isEmpty ? nil : Text(placeholder))
            .textFieldStyle(.roundedBorder)
            .accessibilityLabel(label)
    }

    private func formRow<Content: View>(
        _ label: String, @ViewBuilder content: () -> Content
    ) -> some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            Text(label)
                .appText(.controlLabel)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: labelWidth, alignment: .leading)
            content()
        }
    }

    private static let rollModes: [(value: String, label: String)] = [
        ("Lab", "Lab (per frame)"), ("Darkroom", "Darkroom (one setting)"),
    ]
}

import SwiftUI

/// Native macOS sheet for the current frame's `WireFilmMetadata`, mirroring
/// `film_fields` in `src/app/roll/mod.rs` plus the roll-analysis controls
/// from `roll_controls`. Field edits are debounced and flushed through
/// `store.updateMetadata(_:)` on dismiss; "Apply to roll / folder" copies the
/// details to the other frames of the roll (or folder).
struct FilmRollSheetView: View {
    @Bindable var store: EditorStore
    @State private var metadata: WireFilmMetadata
    @State private var lastCommitted: WireFilmMetadata

    private let labelWidth: CGFloat = 118

    init(store: EditorStore) {
        self.store = store
        let initial = store.editor?.frame.metadata ?? WireFilmMetadata()
        _metadata = State(initialValue: initial)
        _lastCommitted = State(initialValue: initial)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            Text("Film & roll")
                .appText(.panelTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)
            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    filmFields
                    if frameCount > 1 {
                        Button("Apply to roll / folder") {
                            flushMetadata()
                            store.applyMetadataToRoll()
                        }
                        .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                        .help("Copy these details to the other frames")
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    rollAnalysisSection
                }
            }
            .frame(maxHeight: 520)
            HStack(spacing: Spacing.m) {
                Spacer(minLength: 0)
                Button("Done") {
                    flushMetadata()
                    store.showFilmSheet = false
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
            store.showFilmSheet = false
        }
        .onDisappear { flushMetadata() }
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
            textField($metadata.film_stock, placeholder: "Portra 400")
        }
        formRow("ISO") {
            textField($metadata.film_iso, placeholder: "400")
        }
        formRow("Shot at ISO") {
            textField($metadata.shot_at_iso, placeholder: "800 push")
        }
        formRow("Developer") {
            textField($metadata.developer, placeholder: "C-41")
        }
        Text("Camera")
            .appText(.cardTitle)
            .foregroundStyle(EditorColor.foregroundSecondary)
            .padding(.top, Spacing.xs)
        formRow("Camera Make") {
            textField($metadata.camera_make, placeholder: "Nikon")
        }
        formRow("Model") {
            textField($metadata.camera_model, placeholder: "FM2")
        }
        formRow("Lens") {
            textField($metadata.lens, placeholder: "50mm f/1.8")
        }
        formRow("Shutter") {
            textField($metadata.shutter_speed, placeholder: "1/125")
        }
        formRow("Aperture") {
            textField($metadata.aperture, placeholder: "f/8")
        }
        formRow("Notes") {
            textField($metadata.development_notes, placeholder: "")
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
            PixelmatorToggle("Use roll analysis", isOn: useRollBinding)
            if store.settings.use_roll {
                formRow("Roll process") {
                    PixelmatorPicker(
                        selection: rollModeBinding, options: Self.rollModes)
                }
            }
        }
    }

    // MARK: - Helpers

    /// Roll settings commit through the edit transaction (as in the inspector).
    private var useRollBinding: Binding<Bool> {
        Binding(
            get: { store.settings.use_roll },
            set: { value in store.commitSettings { $0.use_roll = value } })
    }

    private var rollModeBinding: Binding<String> {
        Binding(
            get: { store.settings.roll_mode },
            set: { value in store.commitSettings { $0.roll_mode = value } })
    }

    private func textField(_ binding: Binding<String>, placeholder: String) -> some View {
        TextField(placeholder, text: binding)
            .textFieldStyle(.roundedBorder)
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

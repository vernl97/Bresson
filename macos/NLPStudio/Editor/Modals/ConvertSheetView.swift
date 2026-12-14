import AppKit
import SwiftUI

/// Native macOS sheet for `WireConvertDialog`, mirroring
/// `src/app/convert_dialog.rs`: Scan and Print sections, the collapsible
/// "Film base and dye correction" group, and roll balance for >1 frame.
/// Edited as a draft copy (as the egui modal owns its dialog) and handed
/// back through `store.confirmConvertDialog(_:)` on Convert.
struct ConvertSheetView: View {
    @Bindable var store: EditorStore
    @State private var draft: WireConvertDialog
    @State private var showDyeCorrection = false
    private let labelWidth: CGFloat = 118

    init(store: EditorStore) {
        self.store = store
        _draft = State(initialValue: store.roll?.convert_dialog
            ?? WireConvertDialog(targets: [], as_roll: false, settings: WireSettings()))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            Text(title).appText(.panelTitle).foregroundStyle(EditorColor.foregroundPrimary)
            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    scanSection; printSection; dyeDisclosure; rollSection
                }
            }
            .frame(maxHeight: 560)
            footer
        }
        .padding(Spacing.xl).frame(width: 470)
        .accessibilityIdentifier("convert-sheet")
    }

    private var title: String {
        switch (draft.as_roll, draft.targets.count) {
        case (true, let n): return "Convert \(n) frames as a roll"
        case (false, 1): return "Convert 1 frame"
        case (false, let n): return "Convert \(n) frames"
        }
    }

    @ViewBuilder private var scanSection: some View {
        sectionHeader("Scan")
        formRow("Image type") { PixelmatorPicker(selection: $draft.settings.image_type, options: Self.imageTypes) }
        formRow("Scan source") { PixelmatorPicker(selection: sourceBinding, options: Self.sources) }
        Text(Self.sourceInstructions(draft.settings.source)).appText(.caption)
            .foregroundStyle(EditorColor.foregroundTertiary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.leading, labelWidth + Spacing.m)
    }

    @ViewBuilder private var printSection: some View {
        sectionHeader("Print")
        formRow("White balance") { PixelmatorPicker(selection: $draft.settings.wb_mode, options: Self.wbModes) }
        formRow("Colour model") {
            PixelmatorPicker(selection: $draft.settings.color_model, options: Self.colorModels)
                .help("Basic: neutral · Frontier: teal-blues, golden yellows, warm skin · Noritsu: cleaner and cooler · B+W: monochrome · None: no calibration")
        }
        PixelmatorToggle("Auto-crop frames", isOn: $draft.settings.auto_crop)
            .help("Find each uncropped frame inside the film rebate and holder, and straighten it")
    }

    @ViewBuilder private var dyeDisclosure: some View {
        DisclosureGroup(isExpanded: $showDyeCorrection) {
            VStack(alignment: .leading, spacing: Spacing.m) {
                if showsCrosstalk {
                    formRow("Crosstalk") {
                        PixelmatorPicker(selection: $draft.settings.crosstalk, options: crosstalkOptions)
                            .help("Unmixes the dyes' leakage into each other's channels. Film matrices are read off spec sheets for a narrowband scanner (approx); Generic is the engine's own.")
                    }
                    PrecisionSlider(title: "Crosstalk strength", value: crosstalkStrengthBinding, in: 0...150, defaultValue: 100, unit: "%")
                        .help("Percent of the crosstalk correction: 0 is off, more separates colours further")
                }
                formRow("Film base") {
                    PixelmatorPicker(selection: $draft.settings.film_base, options: Self.filmBases)
                        .help("Neutralises the orange mask before analysis. Sampled uses each frame's own border sample.")
                }
                flatFieldRow
            }
            .padding(.top, Spacing.s)
        } label: {
            Text("Film base and dye correction").appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundSecondary)
        }
    }

    @ViewBuilder private var rollSection: some View {
        if draft.targets.count > 1 {
            PixelmatorToggle("Balance as a roll", isOn: $draft.as_roll)
                .help("Analyse the frames together for one consistent roll balance")
        }
        if draft.as_roll {
            formRow("Roll process") {
                PixelmatorPicker(selection: $draft.settings.roll_mode, options: Self.rollModes)
                    .help("Both use the film's channel slopes from the roll. Lab: each frame's own colour and density, like a lab scanner · Darkroom: the whole roll at one colour balance and one exposure")
            }
        }
    }

    @ViewBuilder private var flatFieldRow: some View {
        formRow("Flat field") {
            Text(flatFieldName).appText(.controlLabel)
                .foregroundStyle(EditorColor.foregroundPrimary).lineLimit(1)
            Spacer(minLength: Spacing.s)
            if draft.settings.flat_field != nil {
                Button("Clear") { draft.settings.flat_field = nil }
                    .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
            }
            Button("Choose…") { pickFlatField() }
                .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
        }
        .help("A frame of the bare light source (or clear film leader) shot with the same camera, lens and light. Divides out uneven light and lens falloff.")
    }

    private var footer: some View {
        HStack(spacing: Spacing.m) {
            Spacer(minLength: 0)
            Button("Cancel") { store.dismissConvertDialog() }
                .buttonStyle(PixelmatorPillButtonStyle()).keyboardShortcut(.cancelAction)
            Button("Convert") { store.confirmConvertDialog(draft) }
                .buttonStyle(PixelmatorPrimaryButtonStyle()).keyboardShortcut(.defaultAction)
        }
    }

    private func sectionHeader(_ title: String) -> some View {
        Text(title).appText(.cardTitle).foregroundStyle(EditorColor.foregroundSecondary)
            .padding(.top, Spacing.xs)
    }

    private func formRow<Content: View>(_ label: String, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            Text(label).appText(.controlLabel).foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: labelWidth, alignment: .leading)
            content()
        }
    }

    /// Changing the scan source also resets the film base (egui behaviour).
    private var sourceBinding: Binding<String> {
        Binding(get: { draft.settings.source }, set: { newSource in
            draft.settings.source = newSource
            draft.settings.film_base = Self.defaultFilmBase(newSource)
        })
    }

    private var showsCrosstalk: Bool {
        draft.settings.image_type == "Negative" && draft.settings.color_model != "BlackAndWhite"
    }

    /// `WireSettings.crosstalk_strength` is a `Float`; the slider is `Double`.
    private var crosstalkStrengthBinding: Binding<Double> {
        Binding(
            get: { Double(draft.settings.crosstalk_strength) },
            set: { draft.settings.crosstalk_strength = Float($0) })
    }

    private var crosstalkOptions: [(value: String, label: String)] {
        [(value: "", label: "Generic C-41")]
            + store.presets.crosstalk_profiles.map { (value: $0.value, label: $0.label) }
    }

    private var flatFieldName: String {
        draft.settings.flat_field.map { URL(fileURLWithPath: $0).lastPathComponent } ?? "None"
    }

    private func pickFlatField() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = false
        panel.canChooseFiles = true; panel.canChooseDirectories = false
        if let first = draft.targets.first, let frames = store.roll?.frames, frames.indices.contains(first) {
            panel.directoryURL = URL(fileURLWithPath: frames[first].path).deletingLastPathComponent()
        }
        if panel.runModal() == .OK, let url = panel.url { draft.settings.flat_field = url.path }
    }

    // Option lists: Wire variant names + labels from engine/settings/enums.rs.
    private static let imageTypes: [(value: String, label: String)] = [
        ("Negative", "Negative (C-41 / B&W)"), ("Positive", "Positive (Slide)"), ("EditOnly", "Edit Only (already positive)")]
    private static let sources: [(value: String, label: String)] = [
        ("DigitalCamera", "Digital Camera"), ("VueScanRaw", "VueScan / SilverFast DNG"),
        ("TifScan", "TIF Scan (gamma 1.8 / 2.2)"), ("LinearScan", "Linear Scan (gamma 1.0)")]
    private static let wbModes: [(value: String, label: String)] = [
        ("AutoNeutral", "Auto Neutral"), ("AutoWarm", "Auto Warm"), ("AutoCool", "Auto Cool"), ("AutoMix", "Auto Mix"),
        ("AutoAvg", "Auto Avg"), ("Standard", "Standard"), ("Kodak", "Kodak"), ("Fuji", "Fuji"),
        ("CineT", "Cine-T"), ("CineD", "Cine-D"), ("None", "None"), ("Custom", "Custom")]
    private static let colorModels: [(value: String, label: String)] = [
        ("Basic", "Basic"), ("Frontier", "Frontier"), ("Noritsu", "Noritsu"), ("BlackAndWhite", "B+W"), ("None", "None")]
    private static let filmBases: [(value: String, label: String)] = [
        ("Auto", "Auto (brightest area)"), ("Sampled", "Sampled border"), ("AsShot", "As shot"), ("Off", "Off")]
    private static let rollModes: [(value: String, label: String)] = [
        ("Lab", "Lab (per frame)"), ("Darkroom", "Darkroom (one setting)")]

    private static func defaultFilmBase(_ source: String) -> String {
        (source == "TifScan" || source == "LinearScan") ? "Off" : "Auto"
    }

    private static func sourceInstructions(_ source: String) -> String {
        switch source {
        case "VueScanRaw": return "Sample the film border, or leave the film base on Auto."
        case "TifScan": return "TIF scans are not white balanced: the film base stays off."
        case "LinearScan": return "Linear (gamma 1.0) scans are read as stored; no preparation needed."
        default: return "The film base is neutralised automatically, or sample the unexposed border."
        }
    }
}

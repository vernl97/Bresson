import AppKit
import SwiftUI

// MARK: - Private preview wrappers

private struct PreviewToggleCard: View {
    @State private var isOn: Bool
    init(isOn: Bool) { _isOn = State(initialValue: isOn) }
    var body: some View {
        InspectorCard(title: "Auto White Balance", toggleBinding: $isOn) {
            Text("Tint follows the estimated illuminant.")
                .appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
        }
    }
}

private struct PreviewPrecisionSlider: View {
    let title: String
    let range: ClosedRange<Double>
    let defaultValue: Double
    var step: Double = 1
    var trackGradient: LinearGradient?
    var unit: String?
    var isEnabled: Bool = true
    @State private var value: Double

    init(
        title: String, initialValue: Double, range: ClosedRange<Double>, defaultValue: Double,
        step: Double = 1, trackGradient: LinearGradient? = nil, unit: String? = nil,
        isEnabled: Bool = true
    ) {
        self.title = title; self.range = range; self.defaultValue = defaultValue
        self.step = step; self.trackGradient = trackGradient; self.unit = unit
        self.isEnabled = isEnabled; _value = State(initialValue: initialValue)
    }

    var body: some View {
        PrecisionSlider(
            title: title, value: $value, in: range, defaultValue: defaultValue,
            step: step, trackGradient: trackGradient, unit: unit
        )
        .disabled(!isEnabled)
    }
}

private struct PreviewTonePicker: View {
    @State private var selection: String
    init(initial: String) { _selection = State(initialValue: initial) }
    var body: some View {
        PixelmatorPicker(
            selection: $selection,
            options: [
                (value: "Standard", label: "Print - Standard"),
                (value: "AllSoft", label: "Print - Soft"),
                (value: "AllHard", label: "Print - Hard"),
            ],
            accessibilityLabel: "Tone Profile"
        )
    }
}

private struct PreviewZoneControl: View {
    @State private var selection: String
    init(initial: String) { _selection = State(initialValue: initial) }
    var body: some View {
        PixelmatorSegmentedControl(
            selection: $selection,
            segments: [
                (value: "Midtones", label: "Midtones"),
                (value: "Highlights", label: "Highlights"),
                (value: "Shadows", label: "Shadows"),
            ],
            accessibilityLabel: "Tone Zone"
        )
    }
}

private struct PreviewLabeledToggle: View {
    let label: String
    @State private var isOn: Bool
    init(label: String, isOn: Bool) {
        self.label = label; _isOn = State(initialValue: isOn)
    }
    var body: some View { PixelmatorToggle(label, isOn: $isOn) }
}

@MainActor
private struct PreviewLoadedContent: View {
    @State private var image = PreviewFixtures.sampleImage(seed: 2)

    var body: some View {
        Image(nsImage: image)
            .resizable().aspectRatio(contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: Radius.m, style: .continuous))
            .padding(Spacing.l)
    }
}

private struct ContentStatePreviewFrame<Content: View>: View {
    let content: Content
    init(@ViewBuilder content: () -> Content) { self.content = content() }
    var body: some View {
        content
            .frame(width: 360, height: 260)
            .background(EditorColor.canvas)
            .preferredColorScheme(.dark)
    }
}

// MARK: - Welcome
#Preview("Welcome — Recent Rolls") {
    WelcomeView(store: PreviewFixtures.welcomeStore(recentCount: 4))
        .frame(width: 780, height: 440)
        .preferredColorScheme(.dark)
}
#Preview("Welcome — Empty Recent Rolls") {
    WelcomeView(store: PreviewFixtures.welcomeStore(recentCount: 0))
        .frame(width: 780, height: 440)
        .preferredColorScheme(.dark)
}
#Preview("Welcome Recent Rolls — Standalone") {
    WelcomeRecentRollsView(store: PreviewFixtures.welcomeStore(recentCount: 4))
        .frame(width: 420, height: 420)
        .background(EditorColor.panelBackground)
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .preferredColorScheme(.dark)
}
#Preview("Welcome Close Button") {
    WelcomeCloseButton(action: {})
        .previewCanvas(width: 96, height: 64)
}
#Preview("Welcome Window Background") {
    WelcomeWindowBackground()
        .frame(width: 400, height: 300)
        .preferredColorScheme(.dark)
}

// MARK: - InspectorCard
#Preview("Inspector Card — Basic") {
    InspectorCard(title: "Basic") {
        Text("Source profile, film base, and tone curve.")
            .appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
    }
    .previewPanel()
}
#Preview("Inspector Card — Modified with Reset") {
    InspectorCard(title: "Tone", isModified: true, onReset: {}) {
        Text("Contrast +8 · Highlights −10 · Shadows +12")
            .appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
    }
    .previewPanel()
}
#Preview("Inspector Card — Toggle Binding") {
    PreviewToggleCard(isOn: true)
        .previewPanel()
}
#Preview("Inspector Card — Collapsed Disclosure") {
    InspectorCard(
        title: "Print Character", showsCollapseDisclosure: true, startsCollapsed: true
    ) {
        Text("Hidden while collapsed.")
            .appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
    }
    .previewPanel()
}

// MARK: - PrecisionSlider
#Preview("Precision Slider — Bipolar") {
    PreviewPrecisionSlider(
        title: "Exposure", initialValue: 25, range: -100...100, defaultValue: 0
    )
    .previewPanel(width: 300)
}
#Preview("Precision Slider — Gradient Unipolar") {
    PreviewPrecisionSlider(
        title: "Temperature", initialValue: 62, range: 0...100, defaultValue: 50,
        step: 0.5, trackGradient: EditorColor.tempGradient, unit: "%"
    )
    .previewPanel(width: 300)
}
#Preview("Precision Slider — Disabled") {
    PreviewPrecisionSlider(
        title: "Sharpening", initialValue: 40, range: 0...100, defaultValue: 50,
        isEnabled: false
    )
    .previewPanel(width: 300)
}

// MARK: - Picker controls
#Preview("Pixelmator Picker") {
    PreviewTonePicker(initial: "Standard")
        .previewPanel(width: 300)
}
#Preview("Pixelmator Segmented Control") {
    PreviewZoneControl(initial: "Midtones")
        .previewPanel(width: 300)
}

// MARK: - PixelmatorToggle
#Preview("Pixelmator Toggle — On and Off") {
    HStack(spacing: Spacing.xl) {
        PreviewLabeledToggle(label: "Sharpening", isOn: true)
        PreviewLabeledToggle(label: "Grain", isOn: false)
    }
    .previewPanel(width: 300)
}

// MARK: - ContentStateView
#Preview("Content State — Empty") {
    ContentStatePreviewFrame {
        ContentStateView(state: ContentState<Bool>.empty, onPrimaryAction: {}) { _ in
            EmptyView()
        }
    }
}
#Preview("Content State — Loading") {
    ContentStatePreviewFrame {
        ContentStateView(state: ContentState<Bool>.loading) { _ in EmptyView() }
    }
}
#Preview("Content State — Failed") {
    ContentStatePreviewFrame {
        ContentStateView(
            state: ContentState<Bool>.failed("The file couldn’t be decoded."),
            onRetry: {}
        ) { _ in EmptyView() }
    }
}
#Preview("Content State — Loaded") {
    ContentStatePreviewFrame {
        ContentStateView(state: ContentState<Bool>.loaded(true)) { _ in
            PreviewLoadedContent()
        }
    }
}

// MARK: - ToastOverlay
#Preview("Toast — Info") {
    ToastOverlay(toasts: [
        ToastItem(kind: .info, title: "Analyzing Roll", message: "Reading 36 frames.")
    ])
    .previewCanvas(width: 420, height: 180)
}
#Preview("Toast — Error") {
    ToastOverlay(toasts: [
        ToastItem(
            kind: .error, title: "Export Failed",
            message: "Couldn’t write to the destination folder.")
    ])
    .previewCanvas(width: 420, height: 180)
}
#Preview("Toast — Reveal in Finder") {
    ToastOverlay(
        toasts: [
            ToastItem(
                kind: .success, title: "Export Complete",
                message: "12 frames exported to Positives.", showsRevealInFinder: true)
        ],
        onDismiss: { _ in },
        onRevealInFinder: { _ in }
    )
    .previewCanvas(width: 420, height: 180)
}

// MARK: - StudioButtonStyles
#Preview("Studio Button Styles Gallery") {
    VStack(alignment: .leading, spacing: Spacing.m) {
        HStack(spacing: Spacing.s) {
            Button("Auto Enhance") {}.buttonStyle(PixelmatorPillButtonStyle())
            Button("Reset") {}.buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
        }
        HStack(spacing: Spacing.s) {
            Button("Export") {}.buttonStyle(PixelmatorPrimaryButtonStyle())
            Button("Export") {}.buttonStyle(PixelmatorPrimaryButtonStyle(isCompact: true))
        }
        HStack(spacing: Spacing.s) {
            Button {} label: { Image(systemName: "paintbrush") }
                .buttonStyle(PixelmatorToolButtonStyle(isActive: true))
                .accessibilityLabel("Active Tool")
            Button {} label: { Image(systemName: "bandage") }
                .buttonStyle(PixelmatorToolButtonStyle(isActive: false))
                .accessibilityLabel("Inactive Tool")
            Button {} label: { Image(systemName: "gearshape") }
                .buttonStyle(PixelmatorIconButtonStyle())
                .accessibilityLabel("Settings")
            Button {} label: { Image(systemName: "arrow.counterclockwise") }
                .buttonStyle(PixelmatorIconButtonStyle())
                .accessibilityLabel("Reset")
        }
    }
    .previewPanel(width: 320)
}

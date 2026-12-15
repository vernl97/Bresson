import AppKit
import SwiftUI

/// Native stock macOS 26 full-width dropdown (`NSPopUpButton`) matching
/// Pixelmator Pro's "Moderne Filme" / "3-Wege-Farbtöne" pickers.
struct PixelmatorPicker<Value: Hashable>: View {
    @Binding var selection: Value
    let options: [(value: Value, label: String)]
    let labels: [String]
    var accessibilityLabel: String?
    var accessibilityIdentifier: String?

    @Environment(\.isEnabled) private var isEnabled

    init(
        selection: Binding<Value>,
        options: [(value: Value, label: String)],
        accessibilityLabel: String? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        _selection = selection
        self.options = options
        self.labels = options.map(\.label)
        self.accessibilityLabel = accessibilityLabel
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    private var selectedIndex: Int {
        options.firstIndex(where: { $0.value == selection }) ?? 0
    }

    var body: some View {
        let index = selectedIndex
        FullWidthPopUpButton(
            titles: labels,
            selectedIndex: Binding(
                get: { index },
                set: { idx in
                    if options.indices.contains(idx) {
                        selection = options[idx].value
                    }
                }
            ),
            isEnabled: isEnabled
        )
        .frame(maxWidth: .infinity)
        .frame(height: EditorMetrics.controlHeight)
        .accessibilityLabel(accessibilityLabel ?? (options.indices.contains(index) ? options[index].label : ""))
        .accessibilityIdentifier(accessibilityIdentifier ?? "pixelmator-picker")
    }
}

private struct FullWidthPopUpButton: NSViewRepresentable {
    let titles: [String]
    @Binding var selectedIndex: Int
    let isEnabled: Bool

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSPopUpButton {
        let button = NSPopUpButton(frame: .zero, pullsDown: false)
        button.controlSize = .regular
        button.font = NSFont.systemFont(ofSize: NSFont.systemFontSize(for: .regular), weight: .regular)
        button.setContentHuggingPriority(.defaultLow, for: .horizontal)
        button.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        button.target = context.coordinator
        button.action = #selector(Coordinator.selectionChanged(_:))
        sync(button, coordinator: context.coordinator)
        return button
    }

    func updateNSView(_ nsView: NSPopUpButton, context: Context) {
        context.coordinator.parent = self
        sync(nsView, coordinator: context.coordinator)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSPopUpButton, context: Context) -> CGSize? {
        CGSize(
            width: proposal.width ?? nsView.intrinsicContentSize.width,
            height: EditorMetrics.controlHeight
        )
    }

    private func sync(_ button: NSPopUpButton, coordinator: Coordinator) {
        if coordinator.appliedTitles != titles {
            button.removeAllItems()
            button.addItems(withTitles: titles)
            coordinator.appliedTitles = titles
        }
        if coordinator.appliedSelection != selectedIndex {
            if selectedIndex >= 0, selectedIndex < button.numberOfItems {
                button.selectItem(at: selectedIndex)
            }
            coordinator.appliedSelection = selectedIndex
        }
        if coordinator.appliedEnabled != isEnabled {
            button.isEnabled = isEnabled
            coordinator.appliedEnabled = isEnabled
        }
    }

    @MainActor
    final class Coordinator: NSObject {
        var parent: FullWidthPopUpButton
        var appliedTitles: [String]?
        var appliedSelection: Int = .min
        var appliedEnabled: Bool?
        init(_ parent: FullWidthPopUpButton) { self.parent = parent }

        @objc func selectionChanged(_ sender: NSPopUpButton) {
            let idx = sender.indexOfSelectedItem
            if idx >= 0 {
                parent.selectedIndex = idx
            }
        }
    }
}

extension PixelmatorPicker where Value == String {
    init(
        selection: Binding<String>,
        labels: [String],
        accessibilityLabel: String? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        self.init(
            selection: selection,
            options: labels.map { (value: $0, label: $0) },
            accessibilityLabel: accessibilityLabel,
            accessibilityIdentifier: accessibilityIdentifier
        )
    }
}

/// Native stock macOS 26 segmented picker (Midtones/Highlights/Shadows, Clone/Heal, Dodge/Burn/Erase).
struct PixelmatorSegmentedControl<Value: Hashable>: View {
    @Binding var selection: Value
    let segments: [(value: Value, label: String)]
    let labels: [String]
    var accessibilityLabel: String?
    var accessibilityIdentifier: String?

    @Environment(\.isEnabled) private var isEnabled

    init(
        selection: Binding<Value>,
        segments: [(value: Value, label: String)],
        accessibilityLabel: String? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        _selection = selection
        self.segments = segments
        self.labels = segments.map(\.label)
        self.accessibilityLabel = accessibilityLabel
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    private var selectedIndex: Int {
        segments.firstIndex(where: { $0.value == selection }) ?? 0
    }

    var body: some View {
        let index = selectedIndex
        FullWidthSegmentedControl(
            labels: labels,
            selectedIndex: Binding(
                get: { index },
                set: { idx in
                    if segments.indices.contains(idx) {
                        selection = segments[idx].value
                    }
                }
            ),
            isEnabled: isEnabled
        )
        .frame(maxWidth: .infinity)
        .accessibilityLabel(accessibilityLabel ?? "")
        .accessibilityIdentifier(accessibilityIdentifier ?? "segmented-control")
    }
}

private struct FullWidthSegmentedControl: NSViewRepresentable {
    let labels: [String]
    @Binding var selectedIndex: Int
    let isEnabled: Bool

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSSegmentedControl {
        let control = NSSegmentedControl()
        control.segmentStyle = .automatic
        control.trackingMode = .selectOne
        control.segmentDistribution = .fillEqually
        control.controlSize = .small
        control.setContentHuggingPriority(.defaultLow, for: .horizontal)
        control.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        control.target = context.coordinator
        control.action = #selector(Coordinator.selectionChanged(_:))
        sync(control, coordinator: context.coordinator)
        return control
    }

    func updateNSView(_ nsView: NSSegmentedControl, context: Context) {
        context.coordinator.parent = self
        sync(nsView, coordinator: context.coordinator)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSSegmentedControl, context: Context) -> CGSize? {
        CGSize(
            width: proposal.width ?? nsView.intrinsicContentSize.width,
            height: nsView.intrinsicContentSize.height
        )
    }

    private func sync(_ control: NSSegmentedControl, coordinator: Coordinator) {
        if coordinator.appliedLabels != labels {
            control.segmentCount = labels.count
            for (index, label) in labels.enumerated() {
                control.setLabel(label, forSegment: index)
            }
            coordinator.appliedLabels = labels
        }
        if !labels.isEmpty, selectedIndex >= 0, selectedIndex < control.segmentCount,
           coordinator.appliedSelection != selectedIndex || control.selectedSegment != selectedIndex
        {
            control.selectedSegment = selectedIndex
            coordinator.appliedSelection = selectedIndex
        }
        if coordinator.appliedEnabled != isEnabled {
            control.isEnabled = isEnabled
            coordinator.appliedEnabled = isEnabled
        }
    }

    @MainActor
    final class Coordinator: NSObject {
        var parent: FullWidthSegmentedControl
        var appliedLabels: [String]?
        var appliedSelection: Int = .min
        var appliedEnabled: Bool?
        init(_ parent: FullWidthSegmentedControl) { self.parent = parent }

        @objc func selectionChanged(_ sender: NSSegmentedControl) {
            let idx = sender.selectedSegment
            if idx >= 0 {
                parent.selectedIndex = idx
            }
        }
    }
}

extension PixelmatorSegmentedControl where Value == String {
    init(
        selection: Binding<String>,
        labels: [String],
        accessibilityLabel: String? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        self.init(
            selection: selection,
            segments: labels.map { (value: $0, label: $0) },
            accessibilityLabel: accessibilityLabel,
            accessibilityIdentifier: accessibilityIdentifier
        )
    }
}

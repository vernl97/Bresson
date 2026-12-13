import AppKit
import SwiftUI

/// Native stock macOS 26 full-width dropdown (`NSPopUpButton`) matching
/// Pixelmator Pro's "Moderne Filme" / "3-Wege-Farbtöne" pickers.
struct PixelmatorPicker<Value: Hashable>: View {
    @Binding var selection: Value
    let options: [(value: Value, label: String)]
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
        self.accessibilityLabel = accessibilityLabel
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    private var selectedIndex: Int {
        options.firstIndex(where: { $0.value == selection }) ?? 0
    }

    var body: some View {
        FullWidthPopUpButton(
            titles: options.map(\.label),
            selectedIndex: Binding(
                get: { selectedIndex },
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
        .accessibilityLabel(accessibilityLabel ?? (options.indices.contains(selectedIndex) ? options[selectedIndex].label : ""))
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
        sync(button)
        return button
    }

    func updateNSView(_ nsView: NSPopUpButton, context: Context) {
        context.coordinator.parent = self
        sync(nsView)
    }

    private func sync(_ button: NSPopUpButton) {
        let existing = button.itemTitles
        if existing != titles {
            button.removeAllItems()
            button.addItems(withTitles: titles)
        }
        if selectedIndex >= 0, selectedIndex < button.numberOfItems, button.indexOfSelectedItem != selectedIndex {
            button.selectItem(at: selectedIndex)
        }
        button.isEnabled = isEnabled
    }

    @MainActor
    final class Coordinator: NSObject {
        var parent: FullWidthPopUpButton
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
    var accessibilityLabel: String?
    var accessibilityIdentifier: String?

    init(
        selection: Binding<Value>,
        segments: [(value: Value, label: String)],
        accessibilityLabel: String? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        _selection = selection
        self.segments = segments
        self.accessibilityLabel = accessibilityLabel
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    var body: some View {
        Picker(accessibilityLabel ?? "", selection: $selection) {
            ForEach(Array(segments.enumerated()), id: \.offset) { _, segment in
                Text(segment.label).tag(segment.value)
            }
        }
        .labelsHidden()
        .pickerStyle(.segmented)
        .controlSize(.regular)
        .accessibilityIdentifier(accessibilityIdentifier ?? "segmented-control")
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

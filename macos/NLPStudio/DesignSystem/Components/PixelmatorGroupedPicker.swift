import AppKit
import SwiftUI

/// One titled group of choices in a `PixelmatorGroupedPicker` menu.
struct PixelmatorMenuSection<Value: Hashable> {
    var title: String?
    var options: [(value: Value, label: String)]
}

/// Native stock macOS 26 full-width dropdown (`NSPopUpButton`) whose menu
/// has section headers, separators and a checkmark on the selected choice —
/// Pixelmator Pro's "3-Way Color / Sliders" control switcher.
struct PixelmatorGroupedPicker<Value: Hashable>: View {
    @Binding var selection: Value
    let sections: [PixelmatorMenuSection<Value>]
    var accessibilityLabel: String?
    var accessibilityIdentifier: String?

    @Environment(\.isEnabled) private var isEnabled

    init(
        selection: Binding<Value>,
        sections: [PixelmatorMenuSection<Value>],
        accessibilityLabel: String? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        _selection = selection
        self.sections = sections
        self.accessibilityLabel = accessibilityLabel
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    private var selectedLabel: String {
        for section in sections {
            if let match = section.options.first(where: { $0.value == selection }) {
                return match.label
            }
        }
        return sections.first?.options.first?.label ?? ""
    }

    var body: some View {
        GroupedPopUpButton(
            sections: sections,
            selection: $selection,
            isEnabled: isEnabled
        )
        .frame(maxWidth: .infinity)
        .frame(height: EditorMetrics.controlHeight)
        .accessibilityLabel(accessibilityLabel ?? selectedLabel)
        .accessibilityIdentifier(accessibilityIdentifier ?? "pixelmator-grouped-picker")
    }
}

private struct GroupedPopUpButton<Value: Hashable>: NSViewRepresentable {
    let sections: [PixelmatorMenuSection<Value>]
    @Binding var selection: Value
    let isEnabled: Bool

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSPopUpButton {
        let button = NSPopUpButton(frame: .zero, pullsDown: false)
        button.controlSize = .regular
        button.font = NSFont.systemFont(ofSize: NSFont.systemFontSize(for: .regular), weight: .regular)
        button.setContentHuggingPriority(.defaultLow, for: .horizontal)
        button.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        context.coordinator.button = button
        sync(button, coordinator: context.coordinator)
        return button
    }

    func updateNSView(_ button: NSPopUpButton, context: Context) {
        context.coordinator.parent = self
        context.coordinator.button = button
        sync(button, coordinator: context.coordinator)
    }

    func sizeThatFits(
        _ proposal: ProposedViewSize, nsView: NSPopUpButton, context: Context
    ) -> CGSize? {
        CGSize(
            width: proposal.width ?? nsView.intrinsicContentSize.width,
            height: EditorMetrics.controlHeight
        )
    }

    private var signature: [String] {
        sections.map { section in
            (section.title ?? "") + "\u{1F}" + section.options.map(\.label).joined(separator: "\u{1E}")
        }
    }

    private var flatValues: [Value] {
        sections.flatMap { $0.options.map(\.value) }
    }

    private func sync(_ button: NSPopUpButton, coordinator: Coordinator) {
        let signature = self.signature
        if coordinator.appliedSignature != signature {
            let menu = NSMenu()
            menu.autoenablesItems = false
            var items: [NSMenuItem] = []
            for (sectionIndex, section) in sections.enumerated() {
                if sectionIndex > 0 { menu.addItem(.separator()) }
                if let title = section.title {
                    menu.addItem(.sectionHeader(title: title))
                }
                for option in section.options {
                    let item = NSMenuItem(
                        title: option.label,
                        action: #selector(Coordinator.selectionChanged(_:)),
                        keyEquivalent: ""
                    )
                    item.target = coordinator
                    item.tag = items.count
                    item.isEnabled = true
                    menu.addItem(item)
                    items.append(item)
                }
            }
            button.menu = menu
            coordinator.optionItems = items
            coordinator.appliedSignature = signature
            coordinator.appliedSelection = nil
        }
        let values = flatValues
        let selectedIndex = values.firstIndex(of: selection) ?? 0
        for index in coordinator.optionItems.indices {
            coordinator.optionItems[index].state = index == selectedIndex ? .on : .off
        }
        if coordinator.appliedSelection != selectedIndex,
           coordinator.optionItems.indices.contains(selectedIndex) {
            button.select(coordinator.optionItems[selectedIndex])
            coordinator.appliedSelection = selectedIndex
        }
        if coordinator.appliedEnabled != isEnabled {
            button.isEnabled = isEnabled
            coordinator.appliedEnabled = isEnabled
        }
    }

    @MainActor
    final class Coordinator: NSObject {
        var parent: GroupedPopUpButton
        weak var button: NSPopUpButton?
        var optionItems: [NSMenuItem] = []
        var appliedSignature: [String]?
        var appliedSelection: Int?
        var appliedEnabled: Bool?
        init(_ parent: GroupedPopUpButton) { self.parent = parent }

        @objc func selectionChanged(_ sender: NSMenuItem) {
            let values = parent.flatValues
            guard values.indices.contains(sender.tag) else { return }
            button?.select(sender)
            parent.selection = values[sender.tag]
        }
    }
}

import AppKit

@MainActor
final class ClosureMenuItem: NSMenuItem {
    private var handler: (() -> Void)?

    convenience init(title: String, handler: @escaping () -> Void) {
        self.init(title: title, action: nil, keyEquivalent: "")
        self.handler = handler
        target = self
        action = #selector(fire)
    }

    @objc private func fire() {
        handler?()
    }
}

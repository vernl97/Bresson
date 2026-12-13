import SwiftUI

enum ContentState<Value> {
    case loading
    case empty
    case failed(String)
    case loaded(Value)
}

extension ContentState: Sendable where Value: Sendable {}

struct ContentStateView<Value, Content: View>: View {
    let state: ContentState<Value>
    var emptyTitle: String = "Open a Photo"
    var emptyMessage: String = "Drop a scan or folder here."
    var primaryActionTitle: String = "Open…"
    var isDropTargeted: Bool = false
    var onPrimaryAction: (() -> Void)?
    var onRetry: (() -> Void)?
    var accessibilityIdentifier: String?

    @ViewBuilder private let content: (Value) -> Content

    init(
        state: ContentState<Value>,
        emptyTitle: String = "Open a Photo",
        emptyMessage: String = "Drop a scan or folder here.",
        primaryActionTitle: String = "Open…",
        isDropTargeted: Bool = false,
        onPrimaryAction: (() -> Void)? = nil,
        onRetry: (() -> Void)? = nil,
        accessibilityIdentifier: String? = nil,
        @ViewBuilder content: @escaping (Value) -> Content
    ) {
        self.state = state
        self.emptyTitle = emptyTitle
        self.emptyMessage = emptyMessage
        self.primaryActionTitle = primaryActionTitle
        self.isDropTargeted = isDropTargeted
        self.onPrimaryAction = onPrimaryAction
        self.onRetry = onRetry
        self.accessibilityIdentifier = accessibilityIdentifier
        self.content = content
    }

    var body: some View {
        Group {
            switch state {
            case .loading:
                loadingView
            case .empty:
                emptyView
            case .failed(let message):
                failedView(message: message)
            case .loaded(let value):
                content(value)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityIdentifier(accessibilityIdentifier ?? "content-state")
    }

    private var loadingView: some View {
        ProgressView()
            .controlSize(.regular)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityLabel("Loading")
    }

    private var emptyView: some View {
        ContentUnavailableView {
            Label(emptyTitle, systemImage: "photo.on.rectangle.angled")
        } description: {
            Text(emptyMessage)
        } actions: {
            if let onPrimaryAction {
                Button(primaryActionTitle, action: onPrimaryAction)
                    .buttonStyle(.glass)
                    .controlSize(.large)
                    .accessibilityIdentifier("content-state-primary-action")
            }
        }
        .overlay {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
                    .strokeBorder(EditorColor.accent, lineWidth: Spacing.xxs)
                    .padding(Spacing.xl)
                    .allowsHitTesting(false)
            }
        }
        .animation(EditorAnimation.controlSpring, value: isDropTargeted)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func failedView(message: String) -> some View {
        ContentUnavailableView {
            Label("Couldn’t Open Photo", systemImage: "exclamationmark.triangle")
        } description: {
            Text(message)
        } actions: {
            if let onRetry {
                Button("Try Again", action: onRetry)
                    .buttonStyle(.glass)
                    .controlSize(.large)
                    .accessibilityIdentifier("content-state-retry")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityLabel("Error: \(message)")
    }
}

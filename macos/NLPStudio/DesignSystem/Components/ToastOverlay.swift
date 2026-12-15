import SwiftUI

struct ToastItem: Identifiable, Sendable, Equatable {
    enum Kind: Sendable, Equatable {
        case info
        case success
        case error
    }

    let id: UUID
    var kind: Kind = .info
    var title: String
    var message: String?
    var showsRevealInFinder: Bool = false
    /// When the toast removes itself; local-only toasts get a default lifetime.
    var expiresAt: Date
    /// Stable key of the session toast this item mirrors, if any.
    var wireKey: String?

    init(
        id: UUID = UUID(),
        kind: Kind = .info,
        title: String,
        message: String? = nil,
        showsRevealInFinder: Bool = false,
        expiresAt: Date? = nil,
        wireKey: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.message = message
        self.showsRevealInFinder = showsRevealInFinder
        self.expiresAt = expiresAt
            ?? Date().addingTimeInterval(kind == .error ? 8 : 4)
        self.wireKey = wireKey
    }

    var systemImage: String {
        switch kind {
        case .info: return "info.circle"
        case .success: return "checkmark.circle"
        case .error: return "exclamationmark.triangle"
        }
    }

    var isError: Bool { kind == .error }
}

struct ToastOverlay: View {
    enum Placement: Sendable {
        case bottomRight
        case topCenter
    }

    var toasts: [ToastItem]
    var placement: Placement = .bottomRight
    var onDismiss: ((ToastItem) -> Void)?
    var onRevealInFinder: ((ToastItem) -> Void)?
    var accessibilityIdentifier: String?

    init(
        toasts: [ToastItem],
        placement: Placement = .bottomRight,
        onDismiss: ((ToastItem) -> Void)? = nil,
        onRevealInFinder: ((ToastItem) -> Void)? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        self.toasts = toasts
        self.placement = placement
        self.onDismiss = onDismiss
        self.onRevealInFinder = onRevealInFinder
        self.accessibilityIdentifier = accessibilityIdentifier
    }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var alignment: Alignment {
        placement == .bottomRight ? .bottomTrailing : .top
    }

    private var toastTransition: AnyTransition {
        reduceMotion
            ? .opacity
            : .move(edge: placement == .bottomRight ? .trailing : .top).combined(with: .opacity)
    }

    var body: some View {
        ZStack(alignment: alignment) {
            VStack(spacing: Spacing.s) {
                ForEach(toasts) { toast in
                    toastView(toast)
                        .transition(toastTransition)
                }
            }
            .padding(Spacing.l)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: alignment)
            .animation(
                reduceMotion ? .easeInOut(duration: 0.15) : EditorAnimation.toastSpring,
                value: toasts.map(\.id)
            )
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(accessibilityIdentifier ?? "toast-overlay")
    }

    @ViewBuilder
    private func toastView(_ toast: ToastItem) -> some View {
        HStack(alignment: .center, spacing: Spacing.m) {
            Image(systemName: toast.systemImage)
                .appText(.body)
                .foregroundStyle(tintColor(for: toast))
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: Spacing.xxs) {
                Text(toast.title)
                    .appText(.controlLabel)
                    .foregroundStyle(EditorColor.foregroundPrimary)
                    .lineLimit(1)

                if let message = toast.message {
                    Text(message)
                        .appText(.caption)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            if toast.showsRevealInFinder, let onRevealInFinder {
                Button("Reveal in Finder") { onRevealInFinder(toast) }
                    .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                    .accessibilityIdentifier("toast-reveal-\(toast.id.uuidString)")
            }

            if let onDismiss {
                Button {
                    onDismiss(toast)
                } label: {
                    Image(systemName: "xmark")
                        .appText(.micro)
                }
                .buttonStyle(PixelmatorIconButtonStyle())
                .accessibilityLabel("Dismiss")
                .accessibilityIdentifier("toast-dismiss-\(toast.id.uuidString)")
            }
        }
        .padding(.horizontal, Spacing.l)
        .padding(.vertical, Spacing.m)
        .frame(maxWidth: EditorMetrics.toastMaxWidth, alignment: .leading)
        .modifier(ToastGlassModifier(isError: toast.isError))
        .overlay {
            Capsule(style: .continuous)
                .strokeBorder(EditorColor.panelSpecularStroke, lineWidth: EditorMetrics.hairlineWidth)
        }
        .shadow(
            color: EditorColor.thumbShadow,
            radius: EditorMetrics.toastShadowRadius,
            y: EditorMetrics.toastShadowYOffset
        )
        .contentShape(Capsule(style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(toast.title)
        .accessibilityIdentifier(accessibilityIdentifier.map { "\($0)-\(toast.id.uuidString)" } ?? "\(toast.title)-toast")
    }

    private func tintColor(for toast: ToastItem) -> Color {
        switch toast.kind {
        case .info: return EditorColor.accent
        case .success: return EditorColor.statusPick
        case .error: return EditorColor.statusReject
        }
    }
}

private struct ToastGlassModifier: ViewModifier {
    let isError: Bool

    func body(content: Content) -> some View {
        if isError {
            content.glassEffect(.regular.tint(EditorColor.statusReject.opacity(EditorMetrics.toastGlassTintOpacity)), in: .capsule)
        } else {
            content.glassEffect(.regular, in: .capsule)
        }
    }
}

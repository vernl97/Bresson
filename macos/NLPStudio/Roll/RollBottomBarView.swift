import SwiftUI

/// Floating Liquid Glass progress bar over the roll grid. Hidden until
/// background conversion/export work is running.
/// Every control is a plain button with a subtle hover surface so no
/// glass is stacked on the capsule itself.
struct RollBottomBarView: View {
    @Bindable var store: EditorStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let progressWidth: CGFloat = 84

    private var showAutoProgress: Bool {
        (store.roll?.auto_busy ?? false) || (store.roll?.auto_progress.running ?? false)
    }

    private var showExportProgress: Bool {
        store.roll?.export_progress.running ?? false
    }

    var body: some View {
        if showAutoProgress || showExportProgress {
            HStack(spacing: Spacing.xs) {
                if showAutoProgress {
                    autoSection
                }
                if showAutoProgress && showExportProgress {
                    divider
                }
                if showExportProgress {
                    exportSection
                }
            }
            .padding(.horizontal, Spacing.m)
            .padding(.vertical, Spacing.s)
            .glassEffect(.regular, in: .capsule)
            .shadow(
                color: EditorColor.thumbShadow,
                radius: EditorMetrics.toastShadowRadius,
                y: EditorMetrics.toastShadowYOffset
            )
            .transition(reduceMotion ? AnyTransition.opacity
                : .move(edge: .bottom).combined(with: .opacity))
            .accessibilityIdentifier("roll-bottom-bar")
        }
    }

    // MARK: - Progress

    private var autoSection: some View {
        HStack(spacing: Spacing.s) {
            ProgressView(value: store.roll?.auto_progress.fraction ?? 0)
                .progressViewStyle(.linear)
                .tint(EditorColor.accent)
                .frame(width: progressWidth)

            Text(autoStatusText)
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .lineLimit(1)
                .padding(.trailing, store.roll?.auto_pending == true ? 0 : Spacing.xs)

            if store.roll?.auto_pending == true {
                RollBarTextButton(title: "Stop") {
                    store.stopAutoConvert()
                }
            }
        }
        .padding(.horizontal, Spacing.xs)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("roll-auto-progress")
    }

    private var exportSection: some View {
        HStack(spacing: Spacing.s) {
            ProgressView(value: store.roll?.export_progress.fraction ?? 0)
                .progressViewStyle(.linear)
                .tint(EditorColor.accent)
                .frame(width: progressWidth)

            Text(exportStatusText)
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .lineLimit(1)
                .padding(.trailing, Spacing.xs)
        }
        .padding(.horizontal, Spacing.xs)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("roll-export-progress")
    }

    private var autoStatusText: String {
        if store.roll?.roll_pass == "running" { return "Balancing roll…" }
        let progress = store.roll?.auto_progress ?? WireProgress()
        guard progress.total > 0 else { return "Converting…" }
        return "Converting \(progress.done)/\(progress.total)"
    }

    private var exportStatusText: String {
        let progress = store.roll?.export_progress ?? WireProgress()
        guard progress.total > 0 else { return "Exporting…" }
        return "Exporting \(progress.done)/\(progress.total)"
    }

    // MARK: - Chrome

    private var divider: some View {
        Rectangle()
            .fill(EditorColor.controlHairline)
            .frame(width: EditorMetrics.hairlineWidth, height: Spacing.l)
    }
}

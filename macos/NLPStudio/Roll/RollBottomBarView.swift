import SwiftUI

/// Floating Liquid Glass action bar over the roll grid. Hidden until
/// frames are selected or background conversion/export work is running.
/// Every control is a plain button with a subtle hover surface so no
/// glass is stacked on the capsule itself.
struct RollBottomBarView: View {
    @Bindable var store: EditorStore

    private let progressWidth: CGFloat = 84

    private var selected: [Int] { store.roll?.selected ?? [] }

    private var showAutoProgress: Bool {
        (store.roll?.auto_busy ?? false) || (store.roll?.auto_progress.running ?? false)
    }

    private var showExportProgress: Bool {
        store.roll?.export_progress.running ?? false
    }

    var body: some View {
        if !selected.isEmpty || showAutoProgress || showExportProgress {
            HStack(spacing: Spacing.xs) {
                if !selected.isEmpty {
                    selectionSection
                }
                if !selected.isEmpty && (showAutoProgress || showExportProgress) {
                    divider
                }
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
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .animation(EditorAnimation.panelSpring, value: selected)
            .accessibilityIdentifier("roll-bottom-bar")
        }
    }

    // MARK: - Selection

    private var selectionSection: some View {
        HStack(spacing: Spacing.xxs) {
            Text("\(selected.count) selected")
                .appText(.controlLabel)
                .foregroundStyle(EditorColor.foregroundPrimary)
                .lineLimit(1)
                .padding(.horizontal, Spacing.s)

            divider

            RollBarIconButton(symbol: "flag", help: "Pick") {
                store.flagSelection(.pick)
            }
            RollBarIconButton(symbol: "xmark.circle", help: "Reject") {
                store.flagSelection(.reject)
            }
            RollBarIconButton(symbol: "rotate.left", help: "Rotate Left") {
                store.rotateSelection(clockwise: false)
            }
            RollBarIconButton(symbol: "rotate.right", help: "Rotate Right") {
                store.rotateSelection(clockwise: true)
            }
            RollBarIconButton(symbol: "wand.and.stars", help: "Convert") {
                store.openConvertFor(selected)
            }
            RollBarIconButton(symbol: "square.and.arrow.up", help: "Export") {
                store.openExportFor(selected)
            }
            RollBarIconButton(symbol: "xmark", help: "Deselect") {
                store.clearSelection()
            }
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

// MARK: - Plain bar buttons (shared with Quick Look)

/// A symbol button sized for the floating glass bars. Plain style with a
/// rounded hover fill, never a nested glass surface.
struct RollBarIconButton: View {
    let symbol: String
    var tint: Color = EditorColor.foregroundPrimary
    let help: String
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .appText(.panelSymbol)
                .foregroundStyle(tint)
                .frame(
                    width: EditorMetrics.compactToolButtonDiameter,
                    height: EditorMetrics.compactToolButtonDiameter
                )
                .background {
                    RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                        .fill(isHovered ? EditorColor.controlSurfaceHover : Color.clear)
                }
                .contentShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovered)
        .help(help)
        .accessibilityLabel(help)
    }
}

/// Compact text button ("Stop") for the progress section.
struct RollBarTextButton: View {
    let title: String
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Text(title)
                .appText(.caption)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .padding(.horizontal, Spacing.s)
                .frame(height: EditorMetrics.cardIconButtonDiameter)
                .background {
                    RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                        .fill(isHovered ? EditorColor.controlSurfaceHover : Color.clear)
                }
                .contentShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovered)
    }
}

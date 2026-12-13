import SwiftUI

/// Crop & Straighten inspector card: aspect + lock, quarter turns and
/// mirror, the level tool, auto-detection, and the straighten angle.
/// The crop stays pending in `store.cropState` until Apply/Close; the
/// canvas HUD bar's Cancel discards it.
struct CropToolCardView: View {
    @Bindable var store: EditorStore

    /// Locked when a fixed shape is kept (anything but Free), as in Rust.
    private var isLocked: Bool { store.cropState.aspect != "Free" }

    private var angleBinding: Binding<Double> {
        Binding(
            get: { Double(store.cropState.angle) },
            set: {
                store.cropState.angle = Float($0)
                store.refreshPreviewIfNeeded(force: false)
            }
        )
    }

    var body: some View {
        InspectorCard(title: "Crop & Straighten") {
            VStack(alignment: .leading, spacing: Spacing.s) {
                aspectRow
                transformRow
                PrecisionSlider(
                    title: "Angle",
                    value: angleBinding,
                    in: -45...45,
                    defaultValue: 0,
                    step: 0.1,
                    unit: "°",
                    onDragBegan: { store.isDraggingEdit = true },
                    onDragEnded: {
                        store.isDraggingEdit = false
                        store.refreshPreviewIfNeeded(force: false)
                    },
                    accessibilityIdentifier: "crop-angle-slider"
                )
                    .help("Straighten; or draw a line with the level tool")
                HStack(spacing: Spacing.s) {
                    Spacer(minLength: Spacing.s)
                    Button("Reset") { store.resetCrop() }
                        .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                        .help("Back to the whole frame, unstraightened")
                        .accessibilityIdentifier("crop-reset")
                    Button("Close") { store.applyCrop() }
                        .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                        .help("Apply the crop; Esc cancels it")
                        .accessibilityIdentifier("crop-close")
                }
            }
        }
        .onChange(of: store.cropState.aspect) { _, _ in store.fitCropAspect() }
        .accessibilityIdentifier("crop-tool-card")
    }

    private var aspectRow: some View {
        HStack(spacing: Spacing.s) {
            Text("Aspect").appText(.caption).foregroundStyle(EditorColor.foregroundSecondary)
            PixelmatorPicker(
                selection: $store.cropState.aspect,
                options: store.presets.crop_aspects.map { (value: $0.value, label: $0.label) },
                accessibilityLabel: "Crop aspect"
            )
            .accessibilityIdentifier("crop-aspect-picker")
            Button { store.toggleCropAspectLock() } label: {
                Image(systemName: isLocked ? "lock.fill" : "lock.open")
            }
            .buttonStyle(PixelmatorToolButtonStyle(isActive: isLocked, diameter: EditorMetrics.cardIconButtonDiameter))
            .help(isLocked ? "Aspect locked: click to drag each edge freely" : "Aspect unlocked: click to keep a fixed shape")
            .accessibilityIdentifier("crop-aspect-lock")
        }
    }

    private var transformRow: some View {
        HStack(spacing: Spacing.xs) {
            Button { store.rotateCrop(clockwise: false) } label: { Image(systemName: "rotate.left") }
                .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.cardIconButtonDiameter))
                .help("Rotate left (Cmd+[)")
                .accessibilityIdentifier("crop-rotate-left")
            Button { store.rotateCrop(clockwise: true) } label: { Image(systemName: "rotate.right") }
                .buttonStyle(PixelmatorIconButtonStyle(diameter: EditorMetrics.cardIconButtonDiameter))
                .help("Rotate right (Cmd+])")
                .accessibilityIdentifier("crop-rotate-right")
            Button { store.flipCropHorizontal() } label: {
                Image(systemName: "arrow.left.and.right.righttriangle.left.righttriangle.right")
            }
            .buttonStyle(PixelmatorToolButtonStyle(isActive: store.cropState.flipH, diameter: EditorMetrics.cardIconButtonDiameter))
            .help("Flip horizontally")
            .accessibilityIdentifier("crop-flip-horizontal")
            Button { store.cropState.levelArmed.toggle() } label: { Image(systemName: "level") }
                .buttonStyle(PixelmatorToolButtonStyle(isActive: store.cropState.levelArmed, diameter: EditorMetrics.cardIconButtonDiameter))
                .help("Draw a line along something that should be level")
                .accessibilityIdentifier("crop-level-tool")
            Spacer(minLength: Spacing.s)
            Button("Auto") { store.detectCrop() }
                .buttonStyle(PixelmatorPillButtonStyle(isCompact: true))
                .help("Find the frame inside the film rebate and holder")
                .accessibilityIdentifier("crop-auto")
        }
    }
}

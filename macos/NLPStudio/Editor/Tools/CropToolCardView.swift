import SwiftUI

/// Crop inspector in the Pixelmator Pro layout: a size preset, editable
/// pixel width/height, Auto Crop, the rotate/flip/level buttons, the
/// straighten slider with Auto Straighten, and the guide picker. The crop
/// stays pending in `store.cropState`; the panel footer applies or cancels
/// it, exactly like the reference.
struct CropToolCardView: View {
    @Bindable var store: EditorStore
    @State private var aspectOptions: [(value: String, label: String)]

    init(store: EditorStore) {
        _store = Bindable(wrappedValue: store)
        _aspectOptions = State(initialValue: store.presets.crop_aspects.map {
            (value: $0.value, label: Self.aspectLabel(value: $0.value, fallback: $0.label))
        })
    }

    /// The FFI sends bare variant names (`"TwoThree"`), so map them to the
    /// human labels from Rust `CropAspect::label`.
    private static func aspectLabel(value: String, fallback: String) -> String {
        switch value {
        case "Original": return "Original"
        case "Free": return "Custom Size"
        case "Square": return "1:1"
        case "OneTwo": return "1:2"
        case "TwoThree": return "2:3"
        case "ThreeFour": return "3:4"
        case "FourFive": return "4:5"
        case "FiveSeven": return "5:7"
        case "LetterSheet": return "8.5:11"
        case "NineSixteen": return "9:16"
        default: return fallback
        }
    }
    private static let gridOptions: [(value: CropGridMode, label: String)] = [
        (value: .always, label: "Rule of Thirds"),
        (value: .auto, label: "Rule of Thirds while dragging"),
        (value: .never, label: "None"),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            PixelmatorPicker(
                selection: $store.cropState.aspect,
                options: aspectOptions,
                accessibilityLabel: "Crop size preset",
                accessibilityIdentifier: "crop-aspect-picker"
            )

            sizeRow

            Button {
                store.detectCrop()
            } label: {
                Text("Auto Crop")
            }
            .buttonStyle(CropWideButtonStyle())
            .help("Find the frame inside the film rebate and holder")
            .accessibilityIdentifier("crop-auto")

            transformRow

            sectionRule

            PrecisionSlider(
                title: "Straighten",
                value: $store.cropAngleDegrees,
                in: -45...45,
                defaultValue: 0,
                step: 0.1,
                unit: "°",
                accessibilityIdentifier: "crop-angle-slider"
            )
            .help("Straighten; or use the level tool on the canvas")

            Button {
                store.autoStraightenCrop()
            } label: {
                Text("Auto Straighten")
            }
            .buttonStyle(CropWideButtonStyle())
            .help("Detect the horizon and set the angle, keeping the crop")
            .accessibilityIdentifier("crop-auto-straighten")

            sectionRule

            Text("Overlay")
                .appText(.cardTitle)
                .foregroundStyle(EditorColor.foregroundPrimary)

            PixelmatorPicker(
                selection: $store.cropGridMode,
                options: Self.gridOptions,
                accessibilityLabel: "Crop overlay",
                accessibilityIdentifier: "crop-grid-picker"
            )

            Toggle("Delete Cropped Pixels", isOn: .constant(false))
                .toggleStyle(.checkbox)
                .controlSize(.small)
                .appText(.controlLabel)
                .disabled(true)
                .padding(.top, Spacing.xs)
                .help("Crops stay non-destructive: the scan and its sidecar keep every pixel")
        }
        .onChange(of: store.cropState.aspect) { _, _ in store.fitCropAspect() }
        .onChange(of: store.presets.crop_aspects) { _, aspects in
            aspectOptions = aspects.map {
                (value: $0.value, label: Self.aspectLabel(value: $0.value, fallback: $0.label))
            }
        }
        .accessibilityIdentifier("crop-tool-card")
    }

    // MARK: - Size

    private var sizeRow: some View {
        let size = store.straightenedPixelSize
        let maxW = max(size?.width ?? 1, 1)
        let maxH = max(size?.height ?? 1, 1)
        return HStack(spacing: Spacing.s) {
            CropPixelField(title: "W", value: $store.cropWidthPixels, range: minPixels(maxW)...maxW)
            CropPixelField(title: "H", value: $store.cropHeightPixels, range: minPixels(maxH)...maxH)
        }
    }

    /// The engine keeps at most 45% per inset, so 10% of the frame is the
    /// smallest size a field can ask for.
    private func minPixels(_ full: Int) -> Int {
        min(max(Int(0.10 * Double(full)), 1), full)
    }

    // MARK: - Transform

    private var transformRow: some View {
        HStack(spacing: Spacing.s) {
            Button("Rotate left", systemImage: "rotate.left") {
                store.rotateCrop(clockwise: false)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(CropRowButtonStyle())
            .help("Rotate left (⌘[)")
            .accessibilityIdentifier("crop-rotate-left")

            Button("Rotate right", systemImage: "rotate.right") {
                store.rotateCrop(clockwise: true)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(CropRowButtonStyle())
            .help("Rotate right (⌘])")
            .accessibilityIdentifier("crop-rotate-right")

            Button("Level tool", systemImage: "level") {
                store.cropState.levelArmed.toggle()
            }
            .labelStyle(.iconOnly)
            .buttonStyle(CropRowButtonStyle(isActive: store.cropState.levelArmed))
            .help("Draw a line along something that should be level")
            .accessibilityValue(store.cropState.levelArmed ? "On" : "Off")
            .accessibilityAddTraits(store.cropState.levelArmed ? .isSelected : [])
            .accessibilityIdentifier("crop-level-tool")

            Button("Flip horizontally", systemImage: "arrow.left.and.right.righttriangle.left.righttriangle.right") {
                store.flipCropHorizontal()
            }
            .labelStyle(.iconOnly)
            .buttonStyle(CropRowButtonStyle(isActive: store.cropState.flipH))
            .help("Flip horizontally")
            .accessibilityValue(store.cropState.flipH ? "On" : "Off")
            .accessibilityAddTraits(store.cropState.flipH ? .isSelected : [])
            .accessibilityIdentifier("crop-flip-horizontal")
        }
    }

    private var sectionRule: some View {
        Rectangle()
            .fill(EditorColor.cardHairline)
            .frame(height: EditorMetrics.hairlineWidth)
            .padding(.vertical, Spacing.xs)
    }
}

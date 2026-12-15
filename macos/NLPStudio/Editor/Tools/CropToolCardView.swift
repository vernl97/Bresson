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

    private var angleBinding: Binding<Double> {
        Binding(
            get: { Double(store.cropState.angle) },
            set: {
                store.cropState.angle = Float($0)
            }
        )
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
                value: angleBinding,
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

    /// Full-resolution size of the frame after its quarter turns, then
    /// straighten — mirrors Rust `straightened_size`.
    private var straightenedPixelSize: (width: Int, height: Int)? {
        guard let full = store.fullSize, full.count >= 2 else { return nil }
        let swapped = store.cropState.rotation % 2 == 1
        let w = Double(swapped ? full[1] : full[0])
        let h = Double(swapped ? full[0] : full[1])
        let degrees = Double(abs(store.cropState.angle))
        guard degrees >= 0.01, w >= 2, h >= 2 else { return (Int(w), Int(h)) }
        let a = degrees * .pi / 180
        let c = cos(a), s = sin(a)
        let scale = min(h / (h * c + w * s), w / (w * c + h * s))
        return (max(Int(w * scale), 1), max(Int(h * scale), 1))
    }

    /// Pending crop size in pixels, as the engine will render it.
    private var cropPixels: (width: Int, height: Int) {
        guard let size = straightenedPixelSize else { return (0, 0) }
        let ins = store.cropState.insets
        guard ins.count == 4 else { return (size.width, size.height) }
        func inset(_ v: Float, _ full: Int) -> Int {
            Int((min(max(v, 0), 45) / 100) * Float(full))
        }
        let width = size.width - inset(ins[0], size.width) - inset(ins[2], size.width)
        let height = size.height - inset(ins[1], size.height) - inset(ins[3], size.height)
        return (max(width, 1), max(height, 1))
    }

    private var widthPixels: Binding<Int> {
        Binding(get: { cropPixels.width }, set: { setCropWidth($0) })
    }

    private var heightPixels: Binding<Int> {
        Binding(get: { cropPixels.height }, set: { setCropHeight($0) })
    }

    private var sizeRow: some View {
        let size = straightenedPixelSize
        let maxW = max(size?.width ?? 1, 1)
        let maxH = max(size?.height ?? 1, 1)
        return HStack(spacing: Spacing.s) {
            CropPixelField(title: "W", value: widthPixels, range: minPixels(maxW)...maxW)
            CropPixelField(title: "H", value: heightPixels, range: minPixels(maxH)...maxH)
        }
    }

    /// The engine keeps at most 45% per inset, so 10% of the frame is the
    /// smallest size a field can ask for.
    private func minPixels(_ full: Int) -> Int {
        min(max(Int(0.10 * Double(full)), 1), full)
    }

    private func setCropWidth(_ pixels: Int) {
        guard let width = straightenedPixelSize?.width, width > 0 else { return }
        let fraction = min(max(Double(pixels) / Double(width) * 100, 10), 100)
        var ins = store.cropState.insets
        guard ins.count == 4 else { return }
        let center = (Double(ins[0]) + 100 - Double(ins[2])) / 2
        let left = min(max(center - fraction / 2, 0), 100 - fraction)
        ins[0] = Float(left)
        ins[2] = Float(100 - fraction - left)
        store.cropState.insets = ins
        cropEdited()
    }

    private func setCropHeight(_ pixels: Int) {
        guard let height = straightenedPixelSize?.height, height > 0 else { return }
        let fraction = min(max(Double(pixels) / Double(height) * 100, 10), 100)
        var ins = store.cropState.insets
        guard ins.count == 4 else { return }
        let center = (Double(ins[1]) + 100 - Double(ins[3])) / 2
        let top = min(max(center - fraction / 2, 0), 100 - fraction)
        ins[1] = Float(top)
        ins[3] = Float(100 - fraction - top)
        store.cropState.insets = ins
        cropEdited()
    }

    private func cropEdited() {
        store.cropState.aspect = "Free"
        store.refreshPreviewIfNeeded(force: false)
    }

    // MARK: - Transform

    private var transformRow: some View {
        HStack(spacing: Spacing.s) {
            Button {
                store.rotateCrop(clockwise: false)
            } label: {
                Image(systemName: "rotate.left")
            }
            .buttonStyle(CropRowButtonStyle())
            .help("Rotate left (⌘[)")
            .accessibilityIdentifier("crop-rotate-left")

            Button {
                store.rotateCrop(clockwise: true)
            } label: {
                Image(systemName: "rotate.right")
            }
            .buttonStyle(CropRowButtonStyle())
            .help("Rotate right (⌘])")
            .accessibilityIdentifier("crop-rotate-right")

            Button {
                store.cropState.levelArmed.toggle()
            } label: {
                Image(systemName: "level")
            }
            .buttonStyle(CropRowButtonStyle(isActive: store.cropState.levelArmed))
            .help("Draw a line along something that should be level")
            .accessibilityIdentifier("crop-level-tool")

            Button {
                store.flipCropHorizontal()
            } label: {
                Image(systemName: "arrow.left.and.right.righttriangle.left.righttriangle.right")
            }
            .buttonStyle(CropRowButtonStyle(isActive: store.cropState.flipH))
            .help("Flip horizontally")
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

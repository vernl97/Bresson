import AppKit
import SwiftUI

/// Pixelmator-style compact precision slider with crisp white capsule thumb
/// and subtle center-referenced track (no glaring full-left bar at default 0).
struct PrecisionSlider: View {
    let title: String
    @Binding var value: Double
    let range: ClosedRange<Double>
    let defaultValue: Double
    var step: Double = 1
    var trackGradient: LinearGradient?
    var isAuto: Bool = false
    var unit: String?
    var onDragBegan: (() -> Void)?
    var onDragEnded: (() -> Void)?
    var accessibilityIdentifier: String?

    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isEditing = false
    @State private var editingText = ""
    @State private var isHoveringLabel = false
    @State private var isFineDrag = false
    @State private var dragStartValue: Double?
    @FocusState private var isTextFieldFocused: Bool

    init(
        title: String, value: Binding<Double>, in range: ClosedRange<Double>, defaultValue: Double,
        step: Double = 1, trackGradient: LinearGradient? = nil, isAuto: Bool = false,
        unit: String? = nil, onDragBegan: (() -> Void)? = nil, onDragEnded: (() -> Void)? = nil,
        accessibilityIdentifier: String? = nil
    ) {
        self.title = title; _value = value; self.range = range; self.defaultValue = defaultValue
        self.step = step; self.trackGradient = trackGradient; self.isAuto = isAuto; self.unit = unit
        self.onDragBegan = onDragBegan; self.onDragEnded = onDragEnded; self.accessibilityIdentifier = accessibilityIdentifier
    }

    private var isBipolar: Bool { range.lowerBound < 0 }
    private var span: Double { range.upperBound - range.lowerBound }
    private var isModified: Bool { abs(value - defaultValue) > Double.ulpOfOne }
    private var clampedValue: Double { min(max(value, range.lowerBound), range.upperBound) }
    private var fraction: Double { span > 0 ? (clampedValue - range.lowerBound) / span : 0 }
    private var defaultFraction: Double {
        let clamped = min(max(defaultValue, range.lowerBound), range.upperBound)
        return span > 0 ? (clamped - range.lowerBound) / span : 0
    }

    private var decimalPlaces: Int {
        let magnitude = abs(step)
        let base = magnitude >= 1 ? 0 : magnitude >= 0.1 ? 1 : magnitude >= 0.01 ? 2 : 3
        return base + (isFineDrag ? 1 : 0)
    }

    private func formatted(_ number: Double) -> String {
        let places = min(max(decimalPlaces, 0), 4)
        return number.formatted(
            .number
                .grouping(.never)
                .precision(.fractionLength(places))
        )
    }
    private var displayText: String { formatted(value) + (unit ?? "") }
    private var effectiveStep: Double { let raw = isFineDrag ? step / 10 : step; return raw > 0 ? raw : 1 }
    private func snapped(_ number: Double, step: Double) -> Double {
        let snapped = step > 0 ? (number / step).rounded() * step : number
        return min(max(snapped, range.lowerBound), range.upperBound)
    }

    private func parsed(_ text: String) -> Double? {
        if let value = Double(text) { return value }
        let separator = Locale.current.decimalSeparator ?? ","
        let normalized = text
            .replacingOccurrences(of: separator, with: ".")
            .replacingOccurrences(of: " ", with: "")
        return Double(normalized)
    }

    private func applyTrackDrag(locationX: CGFloat, translationX: CGFloat, width: CGFloat) {
        guard span > 0, width > 0 else { return }
        let fine = NSEvent.modifierFlags.contains(.shift)
        if isFineDrag != fine { isFineDrag = fine }
        if dragStartValue == nil {
            dragStartValue = value
            onDragBegan?()
        }
        let next: Double
        if fine, let start = dragStartValue {
            let delta = Double(translationX) / Double(width) * span * 0.1
            next = snapped(min(max(start + delta, range.lowerBound), range.upperBound), step: effectiveStep)
        } else {
            let f = min(max(Double(locationX / width), 0), 1)
            next = snapped(range.lowerBound + f * span, step: effectiveStep)
        }
        if next != value { value = next }
    }

    private func applyReadoutScrub(translationX: CGFloat) {
        if dragStartValue == nil { dragStartValue = value; onDragBegan?() }
        guard let start = dragStartValue, span > 0 else { return }
        let fine = NSEvent.modifierFlags.contains(.shift)
        if isFineDrag != fine { isFineDrag = fine }
        let delta = Double(translationX) / EditorMetrics.sliderScrubPointsForFullRange * span * (isFineDrag ? 0.1 : 1)
        let next = snapped(min(max(start + delta, range.lowerBound), range.upperBound), step: effectiveStep)
        if next != value { value = next }
    }

    private func endDrag() {
        if dragStartValue != nil { dragStartValue = nil }
        if isFineDrag { isFineDrag = false }
        onDragEnded?()
    }

    private func commitValue(_ next: Double, animated: Bool = false) {
        guard next != value else { return }
        onDragBegan?()
        if animated {
            withAnimation(EditorAnimation.controlSpring) { value = next }
        } else {
            value = next
        }
        onDragEnded?()
    }

    private func resetToDefault() {
        if dragStartValue != nil { dragStartValue = nil }
        if isEditing { isEditing = false }
        let next = snapped(defaultValue, step: step)
        commitValue(next, animated: !reduceMotion)
    }

    private func beginEditing() {
        editingText = formatted(value)
        isEditing = true
        isTextFieldFocused = true
    }

    private func commitEditing() {
        defer { if isEditing { isEditing = false } }
        var text = editingText.trimmingCharacters(in: .whitespacesAndNewlines)
        if let unit, text.hasSuffix(unit) {
            text = String(text.dropLast(unit.count)).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        if let number = parsed(text) {
            let next = snapped(number, step: step > 0 ? step : 1)
            commitValue(next)
        }
    }

    var body: some View {
        let text = displayText
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            HStack(alignment: .center, spacing: Spacing.xs) {
                labelRow
                Spacer(minLength: Spacing.s)
                readout(text)
            }
            track
        }
        .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(title)
        .accessibilityValue(text)
        .accessibilityAdjustableAction { direction in
            let delta = (direction == .increment ? 1 : -1) * effectiveStep
            let next = snapped(
                min(max(clampedValue + delta, range.lowerBound), range.upperBound),
                step: effectiveStep
            )
            commitValue(next)
        }
        .accessibilityIdentifier(accessibilityIdentifier ?? "\(title)-slider")
    }

    private var labelRow: some View {
        Button(action: resetToDefault) {
            HStack(spacing: Spacing.xs) {
                Text(title)
                    .appText(.controlLabel)
                    .foregroundStyle(isAuto ? EditorColor.foregroundPrimary.opacity(EditorMetrics.autoOpacity) : EditorColor.foregroundPrimary)

                if isModified {
                    if isHoveringLabel {
                        Image(systemName: "arrow.counterclockwise")
                            .font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(EditorColor.accent)
                    } else {
                        Circle()
                            .fill(EditorColor.accent)
                            .frame(width: EditorMetrics.modifiedDotDiameter, height: EditorMetrics.modifiedDotDiameter)
                    }
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isModified)
        .onHover { isHoveringLabel = $0 }
        .help(isModified ? "Click to reset \(title)" : title)
        .accessibilityLabel(isModified ? "Reset \(title)" : title)
    }

    @ViewBuilder
    private func readout(_ displayText: String) -> some View {
        Group {
            if isEditing {
                TextField("", text: $editingText)
                    .textFieldStyle(.plain)
                    .multilineTextAlignment(.trailing)
                    .appText(.tabularValue)
                    .focused($isTextFieldFocused)
                    .frame(width: EditorMetrics.valueFieldWidth)
                    .onSubmit(commitEditing)
                    .onExitCommand { editingText = formatted(value); isEditing = false }
                    .onChange(of: isTextFieldFocused) { _, focused in
                        if !focused && isEditing { commitEditing() }
                    }
            } else {
                Text(displayText)
                    .appText(.tabularValue)
                    .foregroundStyle(isAuto ? EditorColor.foregroundPrimary.opacity(EditorMetrics.autoOpacity) : EditorColor.foregroundPrimary)
                    .lineLimit(1)
            }
        }
        .frame(width: EditorMetrics.valueReadoutWidth, alignment: .trailing)
        .contentShape(Rectangle())
        .onTapGesture { beginEditing() }
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { beginEditing() }
        .gesture(
            DragGesture(minimumDistance: Spacing.xxs)
                .onChanged { applyReadoutScrub(translationX: $0.translation.width) }
                .onEnded { _ in endDrag() }
        )
        .help("Click to type, drag to scrub")
    }

    private var track: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let currentThumbWidth = isBipolar ? EditorMetrics.thumbWidth : EditorMetrics.unipolarThumbWidth
            let currentThumbHeight = isBipolar ? EditorMetrics.thumbHeight : EditorMetrics.unipolarThumbHeight
            let thumbTravel = max(width - currentThumbWidth, 0)
            let loFrac = min(fraction, defaultFraction)
            let hiFrac = max(fraction, defaultFraction)
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(EditorColor.sliderTrackEmpty)
                    .frame(height: EditorMetrics.sliderTrackHeight)

                if let trackGradient {
                    Capsule()
                        .fill(trackGradient)
                        .frame(height: EditorMetrics.sliderTrackHeight)
                        .opacity(isAuto ? EditorMetrics.autoOpacity : EditorMetrics.trackGradientOpacity)
                } else if !isBipolar {
                    if fraction > 0 {
                        Capsule()
                            .fill(EditorColor.sliderFill)
                            .frame(width: CGFloat(fraction) * thumbTravel + currentThumbWidth / 2, height: EditorMetrics.sliderTrackHeight)
                            .opacity(isAuto ? EditorMetrics.autoOpacity : 1)
                    }
                } else if isModified {
                    // Subtle center-to-thumb highlight only when adjusted away from default
                    Capsule()
                        .fill(EditorColor.sliderFill)
                        .frame(width: max(CGFloat(hiFrac - loFrac) * width, 2), height: EditorMetrics.sliderTrackHeight)
                        .offset(x: CGFloat(loFrac) * width)
                        .opacity(isAuto ? EditorMetrics.autoOpacity : 1)
                }

                // Subtle default tick mark (visible when thumb moved away on bipolar sliders)
                if isBipolar && isModified {
                    Rectangle()
                        .fill(EditorColor.sliderDefaultNotch)
                        .frame(width: EditorMetrics.sliderNotchWidth, height: EditorMetrics.sliderNotchHeight)
                        .offset(x: CGFloat(defaultFraction) * width - EditorMetrics.sliderNotchWidth / 2)
                }

                // Pixelmator signature white capsule thumb (vertical for bipolar, horizontal for unipolar)
                Capsule()
                    .fill(EditorColor.thumbBackground)
                    .frame(width: currentThumbWidth, height: currentThumbHeight)
                    .shadow(
                        color: EditorColor.thumbShadow,
                        radius: EditorMetrics.thumbShadowRadius,
                        y: EditorMetrics.thumbShadowYOffset
                    )
                    .offset(x: CGFloat(fraction) * thumbTravel)
            }
            .frame(height: EditorMetrics.sliderHitHeight)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { applyTrackDrag(locationX: $0.location.x, translationX: $0.translation.width, width: width) }
                    .onEnded { _ in endDrag() }
            )
            .simultaneousGesture(TapGesture(count: 2).onEnded { resetToDefault() })
            .help("Drag to adjust · Shift-drag for fine · Double-click to reset")
        }
        .frame(height: EditorMetrics.sliderHitHeight)
    }
}

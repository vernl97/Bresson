import SwiftUI

/// Histogram / print-curves card matching Pixelmator Pro's translucent card
/// aesthetic and Bresson's additive RGB blending + 5-zone Lightroom drag:
/// Blacks, Shadows, Exposure, Highlights and Whites.
struct HistogramCardView: View {
    @Bindable var store: EditorStore

    @State private var isExpanded = true
    @State private var hoveredZone: Int?
    @State private var dragZone: Int?
    @State private var lastDragX: CGFloat?
    @State private var plotSize: CGSize = .zero

    private var isFrozen: Bool { store.editor?.hist_frozen ?? false }
    private var editable: Bool { store.isConverted && !isFrozen }

    var body: some View {
        InspectorCard(
            title: store.showPrintCurves ? "Print Curves" : "Histogram",
            toggleBinding: $isExpanded
        ) {
            ZStack {
                plot
                    .gesture(dragGesture(width: plotSize.width))
                    .simultaneousGesture(doubleTapGesture(width: plotSize.width))

                if !store.showPrintCurves {
                    if let zone = dragZone ?? hoveredZone {
                        Rectangle()
                            .fill(EditorColor.foregroundPrimary.opacity(0.06))
                            .frame(width: plotSize.width / 5, height: plotSize.height)
                            .offset(x: CGFloat(zone) * plotSize.width / 5)
                            .allowsHitTesting(false)
                    }
                    clippingCorners
                        .frame(maxHeight: .infinity, alignment: .top)
                }

                if let zone = dragZone ?? hoveredZone, !store.showPrintCurves {
                    zoneBadge(zone)
                }
            }
            .frame(height: EditorMetrics.histogramHeight)
            .onGeometryChange(for: CGSize.self) { $0.size } action: { plotSize = $0 }
            .clipShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
            .onContinuousHover { phase in
                guard editable, !store.showPrintCurves else {
                    if hoveredZone != nil { hoveredZone = nil }
                    return
                }
                switch phase {
                case .active(let point):
                    let next = zone(at: point.x, width: plotSize.width)
                    if hoveredZone != next { hoveredZone = next }
                case .ended:
                    if hoveredZone != nil { hoveredZone = nil }
                }
            }
            .accessibilityIdentifier(store.showPrintCurves ? "print-curves-plot" : "histogram-plot")
        }
    }

    @ViewBuilder
    private var plot: some View {
        if store.showPrintCurves {
            CurvesPlot(samples: store.editor?.curves ?? [])
                .equatable()
        } else {
            HistogramPlot(hist: store.editor?.hist ?? [], frozen: isFrozen)
                .equatable()
        }
    }

    private func clippingColors() -> (left: Color?, right: Color?) {
        guard let hist = store.editor?.hist, hist.count >= 3 else { return (nil, nil) }
        let total = Double(max(hist[0].reduce(0, +), 1))
        func color(endBin: Int) -> Color? {
            let r = hist[0].indices.contains(endBin) && Double(hist[0][endBin]) / total > 0.001
            let g = hist[1].indices.contains(endBin) && Double(hist[1][endBin]) / total > 0.001
            let b = hist[2].indices.contains(endBin) && Double(hist[2][endBin]) / total > 0.001
            guard r || g || b else { return nil }
            if r && g && b { return EditorColor.foregroundPrimary }
            return Color(red: r ? 1 : 0.24, green: g ? 1 : 0.24, blue: b ? 1 : 0.24)
        }
        return (color(endBin: 0), color(endBin: 255))
    }

    private var clippingCorners: some View {
        let clips = clippingColors()
        return HStack {
            cornerTriangle(isRight: false, clipFill: clips.left)
            Spacer()
            cornerTriangle(isRight: true, clipFill: clips.right)
        }
        .padding(Spacing.xxs)
    }

    private func cornerTriangle(isRight: Bool, clipFill: Color?) -> some View {
        let active = isRight ? store.showHighlightClipping : store.showShadowClipping
        let activeColor = isRight ? EditorColor.clipHighlight : EditorColor.clipShadow
        return Button {
            if isRight {
                store.toggleHighlightClipping()
            } else {
                store.toggleShadowClipping()
            }
        } label: {
            CornerTriangleShape(isRight: isRight)
                .fill(clipFill ?? .clear)
                .overlay {
                    CornerTriangleShape(isRight: isRight)
                        .stroke(
                            active ? activeColor : EditorColor.foregroundTertiary,
                            lineWidth: active ? 1.5 : 0.75
                        )
                }
                .frame(width: Spacing.m, height: Spacing.m)
                .frame(
                    width: Spacing.l + Spacing.xs,
                    height: Spacing.l + Spacing.xs,
                    alignment: isRight ? .topTrailing : .topLeading
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(isRight ? "Show Highlight Clipping" : "Show Shadow Clipping")
        .accessibilityLabel(isRight ? "Toggle highlight clipping" : "Toggle shadow clipping")
        .accessibilityValue(active ? "On" : "Off")
    }

    private func zoneBadge(_ zone: Int) -> some View {
        zoneText(zone)
            .appText(.hudBadge)
            .foregroundStyle(EditorColor.foregroundPrimary)
            .padding(.horizontal, Spacing.s)
            .padding(.vertical, Spacing.xxs)
            .background { Capsule().fill(EditorColor.panelBackground) }
            .frame(maxHeight: .infinity, alignment: .bottom)
            .padding(.bottom, Spacing.xs)
            .allowsHitTesting(false)
    }

    private static let signedInteger: FloatingPointFormatStyle<Float> =
        .number.precision(.fractionLength(0)).sign(strategy: .always())
    private static let signedDecimal: FloatingPointFormatStyle<Float> =
        .number.precision(.fractionLength(1)).sign(strategy: .always())

    private func zoneText(_ zone: Int) -> Text {
        let settings = store.settings
        return switch zone {
        case 0: Text("Blacks \(settings.blacks, format: Self.signedInteger)")
        case 1: Text("Shadows \(settings.shadows, format: Self.signedInteger)")
        case 2: Text("Exposure \(settings.print_exposure, format: Self.signedDecimal) EV")
        case 3: Text("Highlights \(settings.highlights, format: Self.signedInteger)")
        default: Text("Whites \(settings.whites, format: Self.signedInteger)")
        }
    }

    private func zone(at x: CGFloat, width: CGFloat) -> Int {
        guard width > 0 else { return 0 }
        return min(max(Int(x / width * 5), 0), 4)
    }

    private func dragGesture(width: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: Spacing.xxs)
            .onChanged { value in
                guard editable, !store.showPrintCurves else { return }
                if dragZone == nil {
                    dragZone = zone(at: value.location.x, width: width)
                    lastDragX = value.location.x
                    store.beginEdit()
                }
                guard let zone = dragZone, let lastX = lastDragX else { return }
                let delta = Double(value.location.x - lastX)
                lastDragX = value.location.x
                applyDrag(translation: delta, zone: zone)
            }
            .onEnded { _ in endDrag() }
    }

    private func doubleTapGesture(width: CGFloat) -> some Gesture {
        SpatialTapGesture(count: 2)
            .onEnded { value in
                guard editable, !store.showPrintCurves else { return }
                resetZone(zone(at: value.location.x, width: width))
            }
    }

    private func applyDrag(translation: Double, zone: Int) {
        store.previewSettings { settings in
            switch zone {
            case 0: settings.blacks = Float(clamped(Double(settings.blacks) + translation * 0.4, limit: 100))
            case 1: settings.shadows = Float(clamped(Double(settings.shadows) + translation * 0.4, limit: 50))
            case 2: settings.print_exposure = Float(clamped(Double(settings.print_exposure) + translation * 0.02, limit: 5))
            case 3: settings.highlights = Float(clamped(Double(settings.highlights) + translation * 0.4, limit: 50))
            default: settings.whites = Float(clamped(Double(settings.whites) + translation * 0.4, limit: 100))
            }
        }
    }

    private func resetZone(_ zone: Int) {
        store.commitSettings { settings in
            switch zone {
            case 0: settings.blacks = 0
            case 1: settings.shadows = 0
            case 2: settings.print_exposure = 0
            case 3: settings.highlights = 0
            default: settings.whites = 0
            }
        }
    }

    private func endDrag() {
        guard dragZone != nil else { return }
        dragZone = nil
        lastDragX = nil
        store.commitCurrentSettings()
    }

    private func clamped(_ value: Double, limit: Double) -> Double {
        min(max(value, -limit), limit)
    }
}

/// Static plot canvas isolated behind `.equatable()` so hover/zone-badge
/// state changes in `HistogramCardView` do not rebuild or redraw it.
private struct HistogramPlot: View, Equatable {
    let hist: [[UInt32]]
    let frozen: Bool

    var body: some View {
        Canvas { ctx, size in
            let plotHeight = max(size.height - Spacing.xs, 1)
            let bottomY = size.height

            for step in 1..<5 {
                let x = size.width * CGFloat(step) / 5
                var line = Path()
                line.move(to: CGPoint(x: x, y: 0))
                line.addLine(to: CGPoint(x: x, y: bottomY))
                ctx.stroke(line, with: .color(EditorColor.cardHairline), lineWidth: EditorMetrics.hairlineWidth)
            }

            guard hist.count >= 3 else { return }
            let smoothed: [[Double]] = (0..<3).map { ch in
                let row = hist[ch]
                let n = row.count
                guard n > 2 else { return row.map(Double.init) }
                return (0..<n).map { i in
                    if i == 0 || i == n - 1 { return Double(row[i]) }
                    return (Double(row[i - 1]) + 2 * Double(row[i]) + Double(row[i + 1])) * 0.25
                }
            }
            let interiorMax = smoothed.flatMap { $0.dropFirst(2).dropLast(2) }.max() ?? 0
            let maxCount = max(interiorMax, 1.0)
            let fillColors: [Color] = frozen
                ? Array(repeating: EditorColor.foregroundTertiary.opacity(0.28), count: 3)
                : [EditorColor.histogramRedFill, EditorColor.histogramGreenFill, EditorColor.histogramBlueFill]
            let strokeColors: [Color] = frozen
                ? Array(repeating: EditorColor.foregroundTertiary, count: 3)
                : [EditorColor.histogramRedStroke, EditorColor.histogramGreenStroke, EditorColor.histogramBlueStroke]

            ctx.drawLayer { layer in
                layer.blendMode = .plusLighter
                for channel in 0..<3 {
                    let row = smoothed[channel]
                    guard row.count > 1 else { continue }
                    var fillPath = Path()
                    var strokePath = Path()
                    fillPath.move(to: CGPoint(x: 0, y: bottomY))
                    for (index, val) in row.enumerated() {
                        let norm = min(max(val / maxCount, 0), 1)
                        let x = size.width * CGFloat(index) / CGFloat(row.count - 1)
                        let y = bottomY - plotHeight * CGFloat(norm)
                        let pt = CGPoint(x: x, y: y)
                        fillPath.addLine(to: pt)
                        if index == 0 { strokePath.move(to: pt) } else { strokePath.addLine(to: pt) }
                    }
                    fillPath.addLine(to: CGPoint(x: size.width, y: bottomY))
                    fillPath.closeSubpath()
                    layer.fill(fillPath, with: .color(fillColors[channel]))
                    layer.stroke(strokePath, with: .color(strokeColors[channel]), lineWidth: 1)
                }
            }
        }
    }
}

private struct CurvesPlot: View, Equatable {
    let samples: [[Float]]

    var body: some View {
        Canvas { ctx, size in
            let inset = Spacing.xs
            let plotWidth = max(size.width - inset * 2, 0)
            let plotHeight = max(size.height - inset * 2, 0)

            for step in 1..<4 {
                let t = CGFloat(step) / 4
                var vertical = Path()
                vertical.move(to: CGPoint(x: inset + plotWidth * t, y: inset))
                vertical.addLine(to: CGPoint(x: inset + plotWidth * t, y: size.height - inset))
                ctx.stroke(vertical, with: .color(EditorColor.cardHairline), lineWidth: EditorMetrics.hairlineWidth)

                var horizontal = Path()
                horizontal.move(to: CGPoint(x: inset, y: inset + plotHeight * t))
                horizontal.addLine(to: CGPoint(x: size.width - inset, y: inset + plotHeight * t))
                ctx.stroke(horizontal, with: .color(EditorColor.cardHairline), lineWidth: EditorMetrics.hairlineWidth)
            }

            if samples.isEmpty {
                var diagonal = Path()
                diagonal.move(to: CGPoint(x: inset, y: size.height - inset))
                diagonal.addLine(to: CGPoint(x: size.width - inset, y: inset))
                ctx.stroke(diagonal, with: .color(EditorColor.foregroundSecondary), lineWidth: EditorMetrics.hairlineWidth * 2)
                return
            }

            let strokes = [EditorColor.histogramRedStroke, EditorColor.histogramGreenStroke, EditorColor.histogramBlueStroke]
            for channel in 0..<3 {
                var path = Path()
                for (index, sample) in samples.enumerated() where sample.count > channel + 1 {
                    let x = inset + plotWidth * CGFloat(min(max(Double(sample[0]), 0), 1))
                    let y = size.height - inset - plotHeight * CGFloat(min(max(Double(sample[channel + 1]), 0), 1))
                    let point = CGPoint(x: x, y: y)
                    if index == 0 { path.move(to: point) } else { path.addLine(to: point) }
                }
                ctx.stroke(path, with: .color(strokes[channel]), lineWidth: 1.5)
            }
        }
    }
}

private struct CornerTriangleShape: Shape {
    let isRight: Bool

    func path(in rect: CGRect) -> Path {
        var p = Path()
        if isRight {
            p.move(to: CGPoint(x: rect.maxX, y: rect.minY))
            p.addLine(to: CGPoint(x: rect.minX, y: rect.minY))
            p.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY))
        } else {
            p.move(to: CGPoint(x: rect.minX, y: rect.minY))
            p.addLine(to: CGPoint(x: rect.maxX, y: rect.minY))
            p.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
        }
        p.closeSubpath()
        return p
    }
}

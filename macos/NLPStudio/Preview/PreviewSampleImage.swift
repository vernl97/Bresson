import AppKit

extension PreviewFixtures {
    /// Procedurally drawn landscape used as a stand-in photo for previews.
    /// No filesystem or asset-catalog access; deterministic per `seed`.
    static func sampleImage(
        seed: Int = 0, size: NSSize = NSSize(width: 720, height: 480),
        negative: Bool = false
    ) -> NSImage {
        NSImage(size: size, flipped: false) { rect in
            let palettes: [[NSColor]] = [
                [rgb(0.14, 0.32, 0.58), rgb(0.93, 0.56, 0.36), rgb(0.99, 0.84, 0.58)],
                [rgb(0.09, 0.28, 0.34), rgb(0.95, 0.60, 0.40), rgb(0.99, 0.87, 0.64)],
                [rgb(0.20, 0.25, 0.52), rgb(0.86, 0.45, 0.52), rgb(0.99, 0.78, 0.57)],
                [rgb(0.16, 0.36, 0.30), rgb(0.92, 0.68, 0.38), rgb(0.99, 0.88, 0.66)],
                [rgb(0.24, 0.30, 0.42), rgb(0.84, 0.52, 0.38), rgb(0.97, 0.80, 0.60)],
            ]
            var palette = palettes[abs(seed) % palettes.count]
            if negative {
                palette = [invert(palette[0]), invert(palette[1]), invert(palette[2])]
            }
            NSGradient(colors: palette)?.draw(in: rect, angle: 90)

            // Sun / moon disc.
            let sunX = size.width * (0.22 + 0.13 * CGFloat((seed * 37) % 5))
            let sunY = size.height * (negative ? 0.36 : 0.64)
            let sunRadius = size.width * 0.085
            (negative ? palette[2] : NSColor(calibratedWhite: 1, alpha: 0.88)).setFill()
            NSBezierPath(ovalIn: NSRect(
                x: sunX - sunRadius, y: sunY - sunRadius,
                width: sunRadius * 2, height: sunRadius * 2)).fill()

            // Layered hills.
            let offsets = [CGFloat((seed % 3)) * 0.05, CGFloat(((seed + 1) % 4)) * 0.04]
            for layer in 0..<3 {
                let baseY = size.height * (0.12 + CGFloat(layer) * 0.13)
                let path = NSBezierPath()
                path.move(to: NSPoint(x: 0, y: 0))
                path.line(to: NSPoint(x: 0, y: baseY))
                let peaks = 4 + layer
                for step in 0...peaks {
                    let t = CGFloat(step) / CGFloat(peaks)
                    let x = t * size.width
                    let wave = sin(t * .pi * CGFloat(peaks) * 0.75
                        + CGFloat(seed) * 0.9 + CGFloat(layer) * 1.7)
                    let peak = size.height * (0.13 + offsets[layer % 2]) * (0.55 + 0.45 * wave)
                    path.line(to: NSPoint(x: x, y: baseY + peak))
                }
                path.line(to: NSPoint(x: size.width, y: 0))
                path.close()
                let tone = 0.10 + CGFloat(layer) * 0.07
                let fill = negative
                    ? NSColor(calibratedRed: 0.72 - tone * 0.5, green: 0.78 - tone * 0.4,
                              blue: 0.70 - tone * 0.6, alpha: 1)
                    : NSColor(calibratedRed: tone * 0.55, green: tone * 0.78,
                              blue: tone * 0.72, alpha: 1)
                fill.setFill()
                path.fill()
            }

            // Subtle vignette for a photographic feel.
            let vignette = NSGradient(
                colors: [NSColor(calibratedWhite: 0, alpha: 0),
                         NSColor(calibratedWhite: 0, alpha: 0.28)],
                atLocations: [0.62, 1.0], colorSpace: .sRGB)
            vignette?.draw(in: rect, relativeCenterPosition: .zero)
            return true
        }
    }

    private static func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat) -> NSColor {
        NSColor(calibratedRed: r, green: g, blue: b, alpha: 1)
    }

    private static func invert(_ color: NSColor) -> NSColor {
        let c = color.usingColorSpace(.sRGB) ?? color
        return NSColor(calibratedRed: 1 - c.redComponent, green: 1 - c.greenComponent,
                       blue: 1 - c.blueComponent, alpha: 1)
    }
}

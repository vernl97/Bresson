import Foundation

/// One colour wheel: the whole-image Master wheel or one tonal range.
enum ColorBalanceWheelTarget: String, CaseIterable, Identifiable, Sendable {
    case master = "Master"
    case highlights = "Highlights"
    case midtones = "Midtones"
    case shadows = "Shadows"

    var id: String { rawValue }
    var title: String { rawValue }

    var accessibilityKey: String {
        switch self {
        case .master: "master"
        case .highlights: "highlights"
        case .midtones: "midtones"
        case .shadows: "shadows"
        }
    }

    /// Highlight/midtone/shadow order in the 3-way view.
    static let threeWay: [ColorBalanceWheelTarget] = [.highlights, .midtones, .shadows]
}

/// Which control the Color Balance card shows: the Master or 3-way colour
/// wheels, or the legacy C/M/Y sliders for one tonal range.
enum ColorBalanceMode: String, CaseIterable, Identifiable, Sendable {
    case master = "Master"
    case threeWay = "3-Way Color"
    case shadows = "Shadows"
    case midtones = "Midtones"
    case highlights = "Highlights"

    var id: String { rawValue }
    var title: String { rawValue }

    /// The single wheel shown in Master mode; nil for 3-way and sliders.
    var singleWheelTarget: ColorBalanceWheelTarget? {
        self == .master ? .master : nil
    }

    /// The tonal range whose sliders are shown; nil for wheels.
    var sliderTarget: ColorBalanceWheelTarget? {
        switch self {
        case .master, .threeWay: nil
        case .shadows: .shadows
        case .midtones: .midtones
        case .highlights: .highlights
        }
    }
}

/// Stored 3-way colour balance values for one tonal range.
struct ColorBalanceToneValues: Equatable, Sendable {
    var cyan: Double = 0
    var magenta: Double = 0
    var yellow: Double = 0
    /// Percent, -100...100 (`*_sat` in `Settings`).
    var saturation: Double = 0

    var isNeutral: Bool {
        abs(cyan) < 0.0005 && abs(magenta) < 0.0005 && abs(yellow) < 0.0005
            && abs(saturation) < 0.0005
    }
}

/// The four on-screen controls of one colour wheel, derived losslessly from
/// `ColorBalanceToneValues`:
/// - `x`/`y`: colour puck in the unit disk (right = magenta, down = cyan);
/// - `saturation`: left arc, -1...1;
/// - `brightness`: right arc, -1...1 — the neutral C·M·Y mean, negated so
///   positive brightens (positive C·M·Y subtracts light from all channels).
struct ColorBalanceWheelState: Equatable, Sendable {
    static let channelLimit = 75.0
    /// Brightness arc travel in C·M·Y units; leaving 5 CC of headroom keeps
    /// the puck position recoverable even at full brightness.
    static let brightnessLimit = 70.0
    private static let epsilon = 1e-12

    var x: Double
    var y: Double
    var saturation: Double
    var brightness: Double

    init(x: Double = 0, y: Double = 0, saturation: Double = 0, brightness: Double = 0) {
        let length = hypot(x, y)
        let scale = length > 1 ? 1 / length : 1
        self.x = x * scale
        self.y = y * scale
        self.saturation = min(max(saturation, -1), 1)
        self.brightness = min(max(brightness, -1), 1)
    }

    init(values: ColorBalanceToneValues) {
        let limit = Self.channelLimit
        let c = min(max(values.cyan, -limit), limit)
        let m = min(max(values.magenta, -limit), limit)
        let y = min(max(values.yellow, -limit), limit)
        let mean = (c + m + y) / 3
        let (rc, rm, ry) = (c - mean, m - mean, y - mean)
        let maxResidual = max(abs(rc), abs(rm), abs(ry))
        if maxResidual > Self.epsilon {
            let direction = Self.direction(rc, rm, ry)
            let capacity = Self.capacity(mean: mean, direction: direction)
            let radius = capacity > Self.epsilon ? min(maxResidual / capacity, 1) : 0
            let x0 = rc + 2 * rm
            let y0 = 2 * rc + rm
            let norm = hypot(x0, y0)
            if norm > Self.epsilon, radius > 0 {
                self.init(
                    x: x0 / norm * radius,
                    y: y0 / norm * radius,
                    saturation: values.saturation / 100,
                    brightness: -mean / Self.brightnessLimit
                )
                return
            }
        }
        self.init(
            saturation: values.saturation / 100,
            brightness: -mean / Self.brightnessLimit
        )
    }

    /// Encode back into stored C·M·Y + saturation percent.
    func toneValues() -> ColorBalanceToneValues {
        let limit = Self.channelLimit
        let mean = -min(max(brightness, -1), 1) * Self.brightnessLimit
        let length = hypot(x, y)
        let radius = min(length, 1)
        let unitScale = length > Self.epsilon && radius < length ? radius / length : 1
        let raw = Self.raw(x: x * unitScale, y: y * unitScale)
        let rawMax = max(abs(raw.c), abs(raw.m), abs(raw.y))
        var values = ColorBalanceToneValues(
            saturation: min(max(saturation, -1), 1) * 100
        )
        if radius > Self.epsilon, rawMax > Self.epsilon {
            let direction = Self.direction(raw.c / rawMax, raw.m / rawMax, raw.y / rawMax)
            let scale = radius * Self.capacity(mean: mean, direction: direction)
            values.cyan = min(max(mean + direction.c * scale, -limit), limit)
            values.magenta = min(max(mean + direction.m * scale, -limit), limit)
            values.yellow = min(max(mean + direction.y * scale, -limit), limit)
        } else {
            values.cyan = mean
            values.magenta = mean
            values.yellow = mean
        }
        return values
    }

    /// Spoken colour + strength for accessibility ("Magenta, 40%").
    var colorDescription: String {
        let radius = min(hypot(x, y), 1)
        let amount = Int((radius * 100).rounded())
        guard amount > 0 else { return "Neutral" }
        let degrees = atan2(x, -y) * 180 / .pi
        let normalized = (degrees + 360).truncatingRemainder(dividingBy: 360)
        let name: String
        switch normalized {
        case ..<30, 330...: name = "Red"
        case ..<105: name = "Magenta"
        case ..<165: name = "Blue"
        case ..<210: name = "Cyan"
        case ..<285: name = "Green"
        default: name = "Yellow"
        }
        return "\(name), \(amount)%"
    }

    // MARK: Coordinate mapping

    /// C·M·Y residual for wheel coordinates (right = magenta, down = cyan),
    /// zero-sum so it changes colour without changing brightness.
    private static func raw(x: Double, y: Double) -> (c: Double, m: Double, y: Double) {
        let c = (-x + 2 * y) / 3
        let m = (2 * x - y) / 3
        return (c, m, -c - m)
    }

    private static func direction(
        _ c: Double, _ m: Double, _ y: Double
    ) -> (c: Double, m: Double, y: Double) {
        let peak = max(max(abs(c), abs(m)), max(abs(y), epsilon))
        return (c / peak, m / peak, y / peak)
    }

    /// Largest max-channel residual along `direction` that keeps all three
    /// channels within ±75 CC at this mean brightness.
    private static func capacity(
        mean: Double, direction: (c: Double, m: Double, y: Double)
    ) -> Double {
        let limit = channelLimit
        var capacity = Double.greatestFiniteMagnitude
        for value in [direction.c, direction.m, direction.y] {
            if value > epsilon {
                capacity = min(capacity, (limit - mean) / value)
            } else if value < -epsilon {
                capacity = min(capacity, (limit + mean) / -value)
            }
        }
        return max(capacity.isFinite ? capacity : 0, 0)
    }
}

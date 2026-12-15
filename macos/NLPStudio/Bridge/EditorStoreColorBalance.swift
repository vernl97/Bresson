import Foundation

// Colour balance wheel state <-> `WireSettings` for the Master wheel and the
// three tonal ranges.
extension EditorStore {
    func colorBalanceValues(_ target: ColorBalanceWheelTarget) -> ColorBalanceToneValues {
        let s = settings
        switch target {
        case .master:
            return ColorBalanceToneValues(
                cyan: Double(s.master_cyan), magenta: Double(s.master_tint),
                yellow: Double(s.master_temp), saturation: Double(s.master_sat))
        case .highlights:
            return ColorBalanceToneValues(
                cyan: Double(s.high_cyan), magenta: Double(s.high_tint),
                yellow: Double(s.high_temp), saturation: Double(s.high_sat))
        case .midtones:
            return ColorBalanceToneValues(
                cyan: Double(s.mid_cyan), magenta: Double(s.mid_tint),
                yellow: Double(s.mid_temp), saturation: Double(s.mid_sat))
        case .shadows:
            return ColorBalanceToneValues(
                cyan: Double(s.shadow_cyan), magenta: Double(s.shadow_tint),
                yellow: Double(s.shadow_temp), saturation: Double(s.shadow_sat))
        }
    }

    func colorBalanceState(_ target: ColorBalanceWheelTarget) -> ColorBalanceWheelState {
        ColorBalanceWheelState(values: colorBalanceValues(target))
    }

    func isColorBalanceModified(_ target: ColorBalanceWheelTarget) -> Bool {
        !colorBalanceValues(target).isNeutral
    }

    /// Live preview during a wheel/arc drag (callers bracket with
    /// `beginEdit()` / `commitCurrentSettings()`).
    func previewColorBalance(
        _ target: ColorBalanceWheelTarget, state: ColorBalanceWheelState
    ) {
        let values = state.toneValues()
        previewSettings { s in
            Self.writeColorBalance(target, values, into: &s)
        }
    }

    /// Per-wheel reset button: one undoable edit for that wheel only.
    func resetColorBalance(_ target: ColorBalanceWheelTarget) {
        commitSettings { s in
            Self.writeColorBalance(target, ColorBalanceToneValues(), into: &s)
        }
    }

    private static func writeColorBalance(
        _ target: ColorBalanceWheelTarget,
        _ values: ColorBalanceToneValues,
        into s: inout WireSettings
    ) {
        switch target {
        case .master:
            s.master_cyan = Float(values.cyan)
            s.master_tint = Float(values.magenta)
            s.master_temp = Float(values.yellow)
            s.master_sat = Float(values.saturation)
        case .highlights:
            s.high_cyan = Float(values.cyan)
            s.high_tint = Float(values.magenta)
            s.high_temp = Float(values.yellow)
            s.high_sat = Float(values.saturation)
        case .midtones:
            s.mid_cyan = Float(values.cyan)
            s.mid_tint = Float(values.magenta)
            s.mid_temp = Float(values.yellow)
            s.mid_sat = Float(values.saturation)
        case .shadows:
            s.shadow_cyan = Float(values.cyan)
            s.shadow_tint = Float(values.magenta)
            s.shadow_temp = Float(values.yellow)
            s.shadow_sat = Float(values.saturation)
        }
    }
}

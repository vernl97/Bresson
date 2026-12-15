import Foundation

// 3-way colour balance state <-> `WireSettings` for the three tone wheels.
extension EditorStore {
    func colorBalanceValues(_ tone: ColorBalanceTone) -> ColorBalanceToneValues {
        let s = settings
        switch tone {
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

    func colorBalanceState(_ tone: ColorBalanceTone) -> ColorBalanceWheelState {
        ColorBalanceWheelState(values: colorBalanceValues(tone))
    }

    func isColorBalanceModified(_ tone: ColorBalanceTone) -> Bool {
        !colorBalanceValues(tone).isNeutral
    }

    /// Live preview during a wheel/arc drag (callers bracket with
    /// `beginEdit()` / `commitCurrentSettings()`).
    func previewColorBalance(_ tone: ColorBalanceTone, state: ColorBalanceWheelState) {
        let v = state.toneValues()
        previewSettings { s in
            Self.writeColorBalance(tone, v, into: &s)
        }
    }

    /// Per-wheel reset button: one undoable edit for that tone range only.
    func resetColorBalance(_ tone: ColorBalanceTone) {
        commitSettings { s in
            Self.writeColorBalance(tone, ColorBalanceToneValues(), into: &s)
        }
    }

    private static func writeColorBalance(
        _ tone: ColorBalanceTone, _ v: ColorBalanceToneValues, into s: inout WireSettings
    ) {
        switch tone {
        case .highlights:
            s.high_cyan = Float(v.cyan)
            s.high_tint = Float(v.magenta)
            s.high_temp = Float(v.yellow)
            s.high_sat = Float(v.saturation)
        case .midtones:
            s.mid_cyan = Float(v.cyan)
            s.mid_tint = Float(v.magenta)
            s.mid_temp = Float(v.yellow)
            s.mid_sat = Float(v.saturation)
        case .shadows:
            s.shadow_cyan = Float(v.cyan)
            s.shadow_tint = Float(v.magenta)
            s.shadow_temp = Float(v.yellow)
            s.shadow_sat = Float(v.saturation)
        }
    }
}

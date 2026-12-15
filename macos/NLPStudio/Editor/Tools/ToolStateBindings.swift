import Foundation

// Slider-facing writable properties for the burn/heal brush state, so the
// tool cards can bind with `$store.burnState.sizeValue` etc.

extension BurnToolState {
    var sizeValue: Double {
        get { Double(Self.sizeOf(radius: radius)) }
        set { radius = Self.radiusOf(size: Float(newValue)) }
    }

    var featherValue: Double {
        get { Double(feather) }
        set { feather = Float(newValue) }
    }

    var flowValue: Double {
        get { Double(flow) }
        set { flow = Float(newValue) }
    }
}

extension HealToolState {
    var sizeValue: Double {
        get { Double(Self.sizeOf(radius: radius)) }
        set { radius = Self.radiusOf(size: Float(newValue)) }
    }

    var opacityValue: Double {
        get { Double(opacity) }
        set { opacity = Float(newValue) }
    }
}

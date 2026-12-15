import XCTest
@testable import NLPStudio

/// Math behind the colour wheels: stored C·M·Y values and the wheel puck /
/// saturation / brightness controls round-trip exactly.
final class ColorBalanceModelTests: XCTestCase {
    func testNeutralValuesMapToCenteredWheel() {
        let state = ColorBalanceWheelState(values: ColorBalanceToneValues())
        XCTAssertEqual(state, ColorBalanceWheelState())
        XCTAssertEqual(state.x, 0)
        XCTAssertEqual(state.y, 0)
        XCTAssertEqual(state.saturation, 0)
        XCTAssertEqual(state.brightness, 0)
        XCTAssertEqual(state.colorDescription, "Neutral")

        let values = state.toneValues()
        XCTAssertEqual(values.cyan, 0)
        XCTAssertEqual(values.magenta, 0)
        XCTAssertEqual(values.yellow, 0)
        XCTAssertEqual(values.saturation, 0)
    }

    func testWheelStateRoundTripsThroughStoredValues() {
        let cases: [(x: Double, y: Double, saturation: Double, brightness: Double)] = [
            (0, 0, 0, 0),
            (1, 0, 0, 0),
            (-1, 0, 0.5, -0.25),
            (0, -1, -0.5, 0.75),
            (0, 1, 1, -1),
            (0.4, -0.3, 0.35, -0.2),
            (-0.7, 0.2, -1, 0.8),
            (0.55, 0.55, 0.9, 0.3),
        ]
        for item in cases {
            let state = ColorBalanceWheelState(
                x: item.x, y: item.y,
                saturation: item.saturation, brightness: item.brightness
            )
            let values = state.toneValues()
            XCTAssertLessThanOrEqual(abs(values.cyan), 75.000_001)
            XCTAssertLessThanOrEqual(abs(values.magenta), 75.000_001)
            XCTAssertLessThanOrEqual(abs(values.yellow), 75.000_001)
            XCTAssertEqual(values.saturation, item.saturation * 100, accuracy: 1e-9)

            let back = ColorBalanceWheelState(values: values)
            XCTAssertEqual(back.x, item.x, accuracy: 1e-9)
            XCTAssertEqual(back.y, item.y, accuracy: 1e-9)
            XCTAssertEqual(back.saturation, item.saturation, accuracy: 1e-9)
            XCTAssertEqual(back.brightness, item.brightness, accuracy: 1e-9)
        }
    }

    func testExistingChannelValuesDecodeAndReencodeUnchanged() {
        let triples: [(Double, Double, Double)] = [
            (0, 0, 0), (60, 0, 0), (2, 3, 4), (-30, 20, 10),
            (75, -75, -75), (-75, 75, -75), (75, 75, -75),
            (-20, 50, 10), (12.5, -37.25, 8.75),
        ]
        for (cyan, magenta, yellow) in triples {
            let state = ColorBalanceWheelState(values: ColorBalanceToneValues(
                cyan: cyan, magenta: magenta, yellow: yellow, saturation: 35
            ))
            let values = state.toneValues()
            XCTAssertEqual(values.cyan, cyan, accuracy: 1e-9)
            XCTAssertEqual(values.magenta, magenta, accuracy: 1e-9)
            XCTAssertEqual(values.yellow, yellow, accuracy: 1e-9)
            XCTAssertEqual(values.saturation, 35, accuracy: 1e-9)
        }
    }

    func testPointAndArcsClampToTheirTravel() {
        let state = ColorBalanceWheelState(x: 3, y: 4, saturation: 2, brightness: -3)
        XCTAssertEqual(hypot(state.x, state.y), 1, accuracy: 1e-9)
        XCTAssertEqual(state.x, 0.6, accuracy: 1e-9)
        XCTAssertEqual(state.y, 0.8, accuracy: 1e-9)
        XCTAssertEqual(state.saturation, 1)
        XCTAssertEqual(state.brightness, -1)
    }

    func testBrightnessMovesAllChannelsEquallyAndPositiveBrightens() {
        let state = ColorBalanceWheelState(x: 0, y: 0, brightness: 0.5)
        let values = state.toneValues()
        // Positive brightness subtracts equal C·M·Y (adds light to all channels).
        XCTAssertEqual(values.cyan, -35, accuracy: 1e-9)
        XCTAssertEqual(values.magenta, -35, accuracy: 1e-9)
        XCTAssertEqual(values.yellow, -35, accuracy: 1e-9)

        let decoded = ColorBalanceWheelState(values: values)
        XCTAssertEqual(decoded.x, 0, accuracy: 1e-9)
        XCTAssertEqual(decoded.y, 0, accuracy: 1e-9)
        XCTAssertEqual(decoded.brightness, 0.5, accuracy: 1e-9)
    }

    func testSaturationIsStoredIndependentlyOfTheWheel() {
        let state = ColorBalanceWheelState(x: 0.3, y: -0.2, saturation: 0.6, brightness: 0.25)
        let values = state.toneValues()
        XCTAssertEqual(values.saturation, 60, accuracy: 1e-9)
        let decoded = ColorBalanceWheelState(values: values)
        XCTAssertEqual(decoded.saturation, 0.6, accuracy: 1e-9)
        XCTAssertEqual(decoded.x, state.x, accuracy: 1e-9)
        XCTAssertEqual(decoded.y, state.y, accuracy: 1e-9)
    }

    func testControlModesMapToWheelsAndSliders() {
        XCTAssertEqual(
            ColorBalanceMode.allCases.map(\.title),
            ["Master", "3-Way Color", "Shadows", "Midtones", "Highlights"]
        )
        XCTAssertNil(ColorBalanceMode.master.sliderTarget)
        XCTAssertNil(ColorBalanceMode.threeWay.sliderTarget)
        XCTAssertEqual(ColorBalanceMode.shadows.sliderTarget, .shadows)
        XCTAssertEqual(ColorBalanceMode.midtones.sliderTarget, .midtones)
        XCTAssertEqual(ColorBalanceMode.highlights.sliderTarget, .highlights)

        XCTAssertEqual(ColorBalanceMode.master.singleWheelTarget, .master)
        XCTAssertNil(ColorBalanceMode.threeWay.singleWheelTarget)
        XCTAssertNil(ColorBalanceMode.shadows.singleWheelTarget)
        XCTAssertEqual(ColorBalanceWheelTarget.threeWay, [.highlights, .midtones, .shadows])
    }

    func testColorDescriptionFollowsTheWheelHue() {
        XCTAssertEqual(ColorBalanceWheelState(x: 0, y: -0.5).colorDescription, "Red, 50%")
        XCTAssertEqual(ColorBalanceWheelState(x: 0, y: 0.5).colorDescription, "Cyan, 50%")
        XCTAssertEqual(ColorBalanceWheelState(x: -0.5, y: 0).colorDescription, "Green, 50%")
        XCTAssertEqual(ColorBalanceWheelState(x: 0.5, y: 0).colorDescription, "Magenta, 50%")
    }
}

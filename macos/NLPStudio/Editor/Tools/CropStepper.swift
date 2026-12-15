import SwiftUI

/// Bare stacked chevrons, without the bezel the stock stepper draws.
struct CropStepper: View {
    @Binding var value: Int
    let range: ClosedRange<Int>
    let fieldName: String

    var body: some View {
        VStack(spacing: 0) {
            stepButton("chevron.up", delta: 1)
            stepButton("chevron.down", delta: -1)
        }
    }

    private func stepButton(_ symbol: String, delta: Int) -> some View {
        Button {
            value = min(max(value + delta, range.lowerBound), range.upperBound)
        } label: {
            Image(systemName: symbol)
                .appText(.zoomStepSymbol)
                .foregroundStyle(EditorColor.foregroundSecondary)
                .frame(width: 16, height: 12)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(delta > 0 ? "Increase \(fieldName)" : "Decrease \(fieldName)")
    }
}

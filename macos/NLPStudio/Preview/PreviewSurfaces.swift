import SwiftUI

// MARK: - Preview surfaces

extension View {
    /// Wraps a standalone inspector card in the dark panel surface.
    func previewPanel(width: CGFloat = EditorMetrics.inspectorWidth) -> some View {
        padding(Spacing.l)
            .frame(width: width)
            .background(EditorColor.panelBackground)
            .preferredColorScheme(.dark)
    }

    /// Wraps a standalone overlay/toolbar in the studio canvas.
    func previewCanvas(width: CGFloat = 720, height: CGFloat = 480) -> some View {
        frame(width: width, height: height)
            .background(EditorColor.canvas)
            .preferredColorScheme(.dark)
    }

    /// Wraps a sheet body in a dark window-like preview surface.
    func previewSheet() -> some View {
        padding(Spacing.l)
            .background(EditorColor.panelBackground)
            .preferredColorScheme(.dark)
    }
}

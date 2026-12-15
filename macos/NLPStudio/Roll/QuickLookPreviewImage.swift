import AppKit
import SwiftUI

/// Leaf view owning the thumbnail lookup for Quick Look so thumbnail churn
/// does not re-evaluate the overlay scrim and action pill.
struct QuickLookPreviewImage: View {
    let store: EditorStore
    let frame: WireFrameSummary

    var body: some View {
        Group {
            if let image = thumbImage {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
                    .shadow(
                        color: EditorColor.thumbShadow,
                        radius: EditorMetrics.toastShadowRadius,
                        y: EditorMetrics.toastShadowYOffset
                    )
                    .accessibilityLabel(frame.name)
                    .accessibilityIdentifier("roll-quick-look-image")
            } else {
                Image(systemName: "film")
                    .appText(.toolbarSymbol)
                    .foregroundStyle(EditorColor.foregroundTertiary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel("Loading \(frame.name)")
            }
        }
        .task(id: thumbId) {
            if let id = thumbId { store.requestThumbnail(id) }
        }
    }

    private var thumbId: UInt64? {
        store.showNegatives
            ? (frame.thumb_neg_id ?? frame.thumb_id)
            : frame.thumb_id
    }

    private var thumbImage: NSImage? {
        guard let id = thumbId else { return nil }
        return store.thumbnailImage(id)
    }
}

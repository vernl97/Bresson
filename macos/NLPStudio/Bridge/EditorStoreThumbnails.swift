import AppKit
import Foundation
import Observation

/// Observable box for one thumbnail so views observe only the image they
/// display instead of the whole thumbnail dictionary.
@Observable
@MainActor
final class ThumbnailBox {
    var image: NSImage? = nil
}

extension EditorStore {
    /// Compatibility view for tests/previews: only ids whose image has loaded.
    var thumbImages: [UInt64: NSImage] {
        get { thumbnailBoxes.compactMapValues(\.image) }
        set {
            for id in Array(thumbnailBoxes.keys) where newValue[id] == nil {
                thumbnailBoxes[id]?.image = nil
                thumbnailBoxes.removeValue(forKey: id)
            }
            for (id, image) in newValue {
                let box = thumbnailBoxes[id] ?? ThumbnailBox()
                if thumbnailBoxes[id] == nil { thumbnailBoxes[id] = box }
                if box.image !== image { box.image = image }
            }
            lastThumbnailLiveIds = nil
        }
    }

    /// Thumbnail image for `id`. Reading this observes only that id's box,
    /// so other thumbnails loading/clearing cannot invalidate the view.
    func thumbnailImage(_ id: UInt64) -> NSImage? {
        thumbnailBoxes[id]?.image
    }

    /// Clear every loaded thumbnail (firing each visible tile) and drop the
    /// boxes; `loadThumbnailImages()` recreates nil boxes for live ids.
    func clearThumbnails() {
        for box in thumbnailBoxes.values { box.image = nil }
        thumbnailBoxes.removeAll()
        lastThumbnailLiveIds = nil
    }

    /// Keep one box per live thumbnail id (nil boxes included) and drop
    /// boxes for ids the snapshots no longer reference.
    func syncThumbnailBoxes(live: Set<UInt64>) {
        let stale = thumbnailBoxes.keys.filter { !live.contains($0) }
        for id in stale {
            thumbnailBoxes[id]?.image = nil
            thumbnailBoxes.removeValue(forKey: id)
        }
        for id in live where thumbnailBoxes[id] == nil {
            thumbnailBoxes[id] = ThumbnailBox()
        }
    }

    /// Insert thumbnails for ids views actually need. Background render
    /// events pass `requestedOnly: true` so off-screen frames are not copied
    /// into AppKit images on the main thread.
    func insertThumbnails(_ ids: [UInt64], requestedOnly: Bool = true) {
        var seen: Set<UInt64> = []
        for id in ids {
            guard (!requestedOnly || requestedThumbnailIds.contains(id)),
                  !seen.contains(id),
                  thumbnailBoxes[id]?.image == nil else { continue }
            seen.insert(id)
            guard let image = bridge.getImageRgbCGImage(id: id) else { continue }
            let box = thumbnailBoxes[id] ?? ThumbnailBox()
            if thumbnailBoxes[id] == nil { thumbnailBoxes[id] = box }
            box.image = image
        }
    }

    func requestThumbnail(_ id: UInt64) {
        requestedThumbnailIds.insert(id)
        ensureThumbnail(id)
    }

    func ensureThumbnail(_ id: UInt64) {
        insertThumbnails([id], requestedOnly: false)
    }
}

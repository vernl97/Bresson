import SwiftUI

/// Cache `GridItem` arrays keyed by column count/spacing so the grid does not
/// rebuild an identical array on every body evaluation.
@MainActor
enum GridColumnCache {
    private struct Key: Hashable {
        let count: Int
        let spacing: CGFloat
    }

    private static var cache: [Key: [GridItem]] = [:]

    static func columns(count: Int, spacing: CGFloat) -> [GridItem] {
        let key = Key(count: count, spacing: spacing)
        if let cached = cache[key] { return cached }
        let items = Array(
            repeating: GridItem(.flexible(), spacing: spacing),
            count: count
        )
        cache[key] = items
        return items
    }
}

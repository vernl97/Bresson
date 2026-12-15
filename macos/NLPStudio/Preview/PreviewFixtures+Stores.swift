import AppKit
import SwiftUI

extension PreviewFixtures {
    // MARK: - Stores

    /// Inert store with no session, snapshots, or thumbnails.
    static func emptyStore() -> EditorStore {
        let store = EditorStore(preview: true)
        store.presets = presets
        return store
    }

    static func emptyStore(configure: @MainActor (EditorStore) -> Void) -> EditorStore {
        let store = emptyStore()
        configure(store)
        return store
    }

    /// Welcome screen with recent rolls and generated cover thumbnails.
    static func welcomeStore(recentCount: Int = 4) -> EditorStore {
        let store = emptyStore()
        var roll = WireRollSnapshot()
        roll.screen = "welcome"
        roll.view = "welcome"
        roll.projects = sampleProjects(recentCount)
        roll.defaults = sampleDefaults
        store.roll = roll
        store.thumbImages = thumbMap(
            frameCount: 0, projects: roll.projects, includeNegative: false)
        return store
    }

    static func welcomeStore(
        recentCount: Int = 4, configure: @MainActor (EditorStore) -> Void
    ) -> EditorStore {
        let store = welcomeStore(recentCount: recentCount)
        configure(store)
        return store
    }

    /// Roll grid with sample frames and thumbnails.
    static func rollStore(frameCount: Int = 12) -> EditorStore {
        let store = emptyStore()
        let frames = sampleFrames(count: frameCount)
        let roll = rollSnapshot(frames: frames, view: "roll")
        store.roll = roll
        store.thumbImages = thumbMap(
            frameCount: frameCount, projects: [], includeNegative: true)
        store.gridColumns = 5
        return store
    }

    static func rollStore(
        frameCount: Int = 12, configure: @MainActor (EditorStore) -> Void
    ) -> EditorStore {
        let store = rollStore(frameCount: frameCount)
        configure(store)
        return store
    }

    /// Editor with a converted (or unconverted) frame, preview image, and
    /// thumbnails for the filmstrip/roll.
    static func editorStore(converted: Bool = true) -> EditorStore {
        let store = emptyStore()
        let frames = sampleFrames()
        var first = frames[0]
        first.converted = converted
        first.settings = converted ? sampleSettings : WireSettings()
        var framesWithFirst = frames
        framesWithFirst[0] = first
        let roll = rollSnapshot(frames: framesWithFirst, view: "editor")
        store.roll = roll
        let ed = editorSnapshot(frame: first, converted: converted)
        store.editor = ed
        store.settings = first.settings
        store.cropState = store.cropStateFromSettings(first.settings)
        store.cpuPreviewImage = sampleImage(seed: 0)
        store.thumbImages = thumbMap(
            frameCount: framesWithFirst.count, projects: [], includeNegative: true)
        return store
    }

    static func editorStore(
        converted: Bool = true, configure: @MainActor (EditorStore) -> Void
    ) -> EditorStore {
        let store = editorStore(converted: converted)
        configure(store)
        return store
    }

    /// Editor with document tabs (multi-file open).
    static func tabbedStore() -> EditorStore {
        let store = editorStore()
        store.documentTabs = (0..<3).map { i in
            EditorDocumentTab(url: URL(
                fileURLWithPath: "/Users/preview/Photos/SummerRoll/Portra400_0\(i + 1).tif"))
        }
        return store
    }

    static func tabbedStore(configure: @MainActor (EditorStore) -> Void) -> EditorStore {
        let store = tabbedStore()
        configure(store)
        return store
    }

    /// Editor in a loading or error state for `ContentStateView` previews.
    static func editorStateStore(loading: Bool = false, error: String? = nil) -> EditorStore {
        let store = editorStore()
        if let editor = store.editor {
            var ed = editor
            ed.editor_loading = loading
            ed.editor_error = error
            ed.source_size = nil
            store.editor = ed
        }
        store.cpuPreviewImage = nil
        return store
    }

    static func editorStateStore(
        loading: Bool = false, error: String? = nil, configure: @MainActor (EditorStore) -> Void
    ) -> EditorStore {
        let store = editorStateStore(loading: loading, error: error)
        configure(store)
        return store
    }

    // MARK: - Thumbnails

    private static func thumbMap(
        frameCount: Int, projects: [WireProjectRow], includeNegative: Bool
    ) -> [UInt64: NSImage] {
        var map: [UInt64: NSImage] = [:]
        for i in 0..<frameCount {
            map[UInt64(100 + i)] = sampleImage(seed: i)
            if includeNegative {
                map[UInt64(200 + i)] = sampleImage(seed: i + 3, negative: true)
            }
        }
        for project in projects {
            for (j, id) in project.cover_ids.enumerated() {
                map[id] = sampleImage(seed: Int(id % 11) + j)
            }
        }
        return map
    }
}

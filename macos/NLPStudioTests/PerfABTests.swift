import Foundation
import Observation
@testable import NLPStudio
import XCTest

private final class Flag: @unchecked Sendable {
    nonisolated(unsafe) var fired = false
}

final class PerfABTests: XCTestCase {
    private var tempRoot: URL?

    override func tearDownWithError() throws {
        if let tempRoot {
            try? FileManager.default.removeItem(at: tempRoot)
            self.tempRoot = nil
        }
    }

    @MainActor
    private func observe(_ track: @escaping @MainActor () -> Void, during body: () -> Void) -> Bool {
        let flag = Flag()
        withObservationTracking(track, onChange: { flag.fired = true })
        body()
        return flag.fired
    }

    private func elapsedMs(_ body: () -> Void) -> Double {
        let start = Date()
        body()
        return Date().timeIntervalSince(start) * 1000
    }

    @MainActor
    func testABMetrics() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("PerfAB-\(UUID().uuidString)", isDirectory: true)
        let config = root.appendingPathComponent("config", isDirectory: true)
        let roll = root.appendingPathComponent("roll", isDirectory: true)
        try FileManager.default.createDirectory(at: config, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: roll, withIntermediateDirectories: true)
        tempRoot = root

        let frameCount = 12
        let probe = NlpBridge(configDir: config.path, openPath: nil)
        let first = roll.appendingPathComponent("frame_00.tif")
        XCTAssertTrue(probe.writeSynthNegative(path: first.path, ev: 0))
        for i in 1..<frameCount {
            let dst = roll.appendingPathComponent(String(format: "frame_%02d.tif", i))
            try FileManager.default.copyItem(at: first, to: dst)
        }

        let store = EditorStore(openPath: roll.path, configDir: config.path)
        let deadline = Date().addingTimeInterval(90)
        while store.roll?.frames.count != frameCount, Date() < deadline {
            store.tick()
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertEqual(store.roll?.frames.count, frameCount, "roll never loaded")

        // Give background thumbnail rendering a chance to land, without any
        // views requesting images (exercises eager vs lazy conversion).
        for _ in 0..<25 {
            store.tick()
            try? await Task.sleep(for: .milliseconds(20))
        }
        let thumbsAfterRoll = store.thumbImages.count
        XCTAssertEqual(thumbsAfterRoll, 0,
                       "no view requested thumbnails; store must not eagerly convert them")
        if let firstThumb = store.roll?.frames.first?.thumb_id {
            store.requestThumbnail(firstThumb)
            XCTAssertNotNil(store.thumbImages[firstThumb],
                            "requested thumbnail should load on demand")
        }

        store.send("convert", ["indices": [0], "as_roll": false])
        while store.roll?.frames.first?.converted != true, Date() < deadline {
            store.tick()
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertEqual(store.roll?.frames.first?.converted, true, "frame never converted")

        store.send("open_editor", ["index": 0, "retry_if_failed": false])
        while Date() < deadline {
            store.tick()
            guard let ed = store.editor else {
                try? await Task.sleep(for: .milliseconds(20))
                continue
            }
            if !ed.editor_loading, ed.source_size?.count == 2 { break }
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertNotNil(store.editor, "editor never opened")

        // Warm up snapshots, thumbnails, and preview state.
        for _ in 0..<5 { store.refresh() }
        store.updateReadout(u: 0.5, v: 0.5)

        let noopPreviewMs = elapsedMs {
            for _ in 0..<20 { store.previewSettings { _ in } }
        }
        let noopPreviewInvalidated = observe({
            _ = store.settings
        }, during: {
            store.previewSettings { _ in }
        })

        let refreshMs = elapsedMs {
            for _ in 0..<50 { store.refresh() }
        }

        let burnNoopMs = elapsedMs {
            for _ in 0..<20 { store.burnUpdatePending(nil) }
        }

        let readoutFired = observe({
            _ = store.readoutText
        }, during: {
            for _ in 0..<20 { store.updateReadout(u: 0.5, v: 0.5) }
        })

        print("AB_METRIC thumbs_after_roll=\(thumbsAfterRoll)")
        print("AB_METRIC noop_preview_20_ms=\(String(format: "%.3f", noopPreviewMs))")
        print("AB_METRIC noop_preview_invalidated=\(noopPreviewInvalidated)")
        print("AB_METRIC refresh_50_ms=\(String(format: "%.3f", refreshMs))")
        print("AB_METRIC burn_noop_20_ms=\(String(format: "%.3f", burnNoopMs))")
        print("AB_METRIC readout_20_invalidated=\(readoutFired)")
    }
}

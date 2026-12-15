import Foundation
@testable import NLPStudio
import XCTest

/// Wire-model coverage against a live `NlpBridge`: `WireSettings`,
/// `WireRollSnapshot`, `WireEditorSnapshot` and `WirePresetsCatalog`
/// decoded from real Rust JSON responses (synthetic ColorChecker
/// negative, converted through the session), plus the `HealToolState` /
/// `BurnToolState` log-scale size round-trips mirroring
/// `src/session/tools/{heal,burn}.rs` tests.
final class WireModelTests: XCTestCase {
    private var tempRoot: URL?

    override func tearDownWithError() throws {
        if let tempRoot {
            try? FileManager.default.removeItem(at: tempRoot)
            self.tempRoot = nil
        }
    }

    // MARK: - Live bridge setup

    @MainActor
    private func poll(bridge: NlpBridge, timeout: TimeInterval = 30,
                      _ condition: () -> Bool) async -> Bool
    {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            bridge.tick(visible: [0], negativesShown: false)
            _ = bridge.takeEvents()
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        bridge.tick(visible: [0], negativesShown: false)
        _ = bridge.takeEvents()
        return condition()
    }

    /// Bridge over a temp config dir with the synth roll opened,
    /// converted and (when `openEditor`) loaded in the editor.
    @MainActor
    private func makeBridge(openEditor: Bool) async throws -> (bridge: NlpBridge, roll: URL) {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("NLPStudioWireModels-\(UUID().uuidString)", isDirectory: true)
        let config = root.appendingPathComponent("config", isDirectory: true)
        let roll = root.appendingPathComponent("roll", isDirectory: true)
        try FileManager.default.createDirectory(at: config, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: roll, withIntermediateDirectories: true)
        tempRoot = root

        let bridge = NlpBridge(configDir: config.path, openPath: nil)
        let scan = roll.appendingPathComponent("synth.tif")
        XCTAssertTrue(bridge.writeSynthNegative(path: scan.path, ev: 0))

        XCTAssertTrue(bridge.dispatch(["kind": "open_folder", "dir": roll.path]))
        XCTAssertTrue(bridge.dispatch(["kind": "dismiss_film_dialog"]))
        let loaded = await poll(bridge: bridge) { bridge.rollSnapshot()?.frames.count == 1 }
        XCTAssertTrue(loaded, "roll never loaded: \(String(describing: bridge.rollSnapshot()))")

        XCTAssertTrue(bridge.dispatch(["kind": "convert", "indices": [0], "as_roll": false]))
        let converted = await poll(bridge: bridge) {
            bridge.rollSnapshot()?.frames.first?.converted == true
        }
        XCTAssertTrue(converted, "frame never converted: \(String(describing: bridge.rollSnapshot()))")

        if openEditor {
            XCTAssertTrue(bridge.dispatch([
                "kind": "open_editor", "index": 0, "retry_if_failed": false,
            ]))
            let ready = await poll(bridge: bridge) {
                guard let snap = bridge.editorSnapshot() else { return false }
                return !snap.editor_loading && snap.source_size?.count == 2
            }
            XCTAssertTrue(ready, "editor source never became ready")
        }
        return (bridge, roll)
    }

    // MARK: - Presets catalog

    @MainActor
    func testPresetsCatalogDecodesFromLiveBridge() async throws {
        let (bridge, _) = try await makeBridge(openEditor: false)
        let catalog = try XCTUnwrap(bridge.presetsCatalog(), "presetsCatalog() returned nil")

        func values(_ choices: [WirePresetChoice]) -> [String] { choices.map(\.value) }
        XCTAssertTrue(values(catalog.tone_profiles).contains("Standard"))
        XCTAssertTrue(values(catalog.tone_profiles).contains("AllHard"))
        XCTAssertTrue(values(catalog.wb_modes).contains("AutoNeutral"))
        XCTAssertTrue(values(catalog.luts).contains("Frontier"))
        XCTAssertTrue(values(catalog.luts).contains("Natural"))
        XCTAssertTrue(values(catalog.color_models).contains("Basic"))
        XCTAssertTrue(values(catalog.sources).contains("DigitalCamera"))
        XCTAssertTrue(values(catalog.export_formats).contains("Tiff"))
        XCTAssertTrue(values(catalog.output_spaces).contains("Srgb"))
        XCTAssertFalse(catalog.crosstalk_profiles.isEmpty)
        XCTAssertTrue(catalog.crosstalk_profiles.allSatisfy { !$0.value.isEmpty && !$0.label.isEmpty })
        XCTAssertTrue(values(catalog.film_stocks).contains("Kodak Gold 200"))
        XCTAssertTrue(catalog.film_stocks.allSatisfy { !$0.value.isEmpty && !$0.value.contains("(approx)") })
        XCTAssertEqual(catalog.builtin_export_presets.count, 3)

        // Re-encoding the decoded catalog must decode back identically.
        let data = try JSONEncoder().encode(catalog)
        let roundTripped = try JSONDecoder().decode(WirePresetsCatalog.self, from: data)
        XCTAssertEqual(roundTripped, catalog)
    }

    // MARK: - Roll snapshot + settings

    @MainActor
    func testNewFolderWaitsForFilmDialogBeforeAutoConverting() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("NLPStudioFirstOpen-\(UUID().uuidString)", isDirectory: true)
        let config = root.appendingPathComponent("config", isDirectory: true)
        let roll = root.appendingPathComponent("roll", isDirectory: true)
        try FileManager.default.createDirectory(at: config, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: roll, withIntermediateDirectories: true)
        tempRoot = root

        let bridge = NlpBridge(configDir: config.path, openPath: nil)
        let scan = roll.appendingPathComponent("synth.tif")
        XCTAssertTrue(bridge.writeSynthNegative(path: scan.path, ev: 0))
        XCTAssertTrue(bridge.dispatch(["kind": "open_folder", "dir": roll.path]))
        XCTAssertEqual(bridge.rollSnapshot()?.film_dialog_pending, true)

        let ready = await poll(bridge: bridge) {
            bridge.rollSnapshot()?.frames.first?.proxy.kind == "ready"
        }
        XCTAssertTrue(ready, "proxy never loaded")
        for _ in 0..<15 {
            bridge.tick(visible: [0], negativesShown: false)
            _ = bridge.takeEvents()
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertEqual(bridge.rollSnapshot()?.frames.first?.converted, false)
        XCTAssertEqual(bridge.rollSnapshot()?.frames.first?.auto, "on")

        XCTAssertTrue(bridge.dispatch(["kind": "dismiss_film_dialog"]))
        XCTAssertEqual(bridge.rollSnapshot()?.film_dialog_pending, false)
        let converted = await poll(bridge: bridge) {
            bridge.rollSnapshot()?.frames.first?.converted == true
        }
        XCTAssertTrue(converted, "auto conversion did not start after closing the dialog")
    }

    @MainActor
    func testRollSnapshotAndSettingsDecodeFromLiveBridge() async throws {
        let (bridge, roll) = try await makeBridge(openEditor: false)
        let snapshot = try XCTUnwrap(bridge.rollSnapshot(), "rollSnapshot() returned nil")

        XCTAssertGreaterThan(snapshot.revision, 0)
        XCTAssertEqual(snapshot.folder, roll.path)
        XCTAssertEqual(snapshot.frames.count, 1)
        XCTAssertEqual(snapshot.shown, [0])
        XCTAssertFalse(snapshot.film_dialog_pending)

        let frame = try XCTUnwrap(snapshot.frames.first)
        XCTAssertEqual(frame.name, "synth.tif")
        XCTAssertTrue(frame.path.hasSuffix("synth.tif"))
        XCTAssertEqual(frame.flag, .none)
        XCTAssertTrue(frame.converted)
        XCTAssertFalse(frame.is_roll)

        // WireSettings: live defaults from Rust `Settings::default`.
        let settings = frame.settings
        XCTAssertEqual(settings.tone_profile, "Standard")
        XCTAssertEqual(settings.lut, "Frontier")
        XCTAssertEqual(settings.post_saturation, 5)
        XCTAssertEqual(settings.wb_mode, "AutoNeutral")
        XCTAssertEqual(settings.source, "TifScan")
        XCTAssertEqual(settings.color_model, "Basic")
        XCTAssertEqual(settings.chroma_denoise, 25)
        XCTAssertEqual(settings.lut_strength, 100)
        XCTAssertTrue(settings.burn.isEmpty)
        XCTAssertTrue(settings.heal.isEmpty)
        XCTAssertEqual(snapshot.defaults.settings.tone_profile, "Standard")
        XCTAssertEqual(snapshot.defaults.settings.lut, "Frontier")
        XCTAssertEqual(snapshot.defaults.settings.post_saturation, 5)

        // Opened folders are remembered as projects for the welcome screen.
        XCTAssertEqual(snapshot.projects.map(\.dir), [roll.path])

        // Settings round-trip through Codable unchanged.
        let data = try JSONEncoder().encode(settings)
        XCTAssertEqual(try JSONDecoder().decode(WireSettings.self, from: data), settings)
    }

    func testWireProjectRowDecodesSummaryAndCovers() throws {
        let json = """
        {
          "dir": "/tmp/roll-a",
          "summary": {
            "loaded": true,
            "exists": true,
            "info": {
              "name": "Summer",
              "date": "2026-06",
              "metadata": {"film_stock": "Portra 400"},
              "notes": "",
              "created": 1700000000
            },
            "count": 36,
            "edited": 1700000100
          },
          "cover_ids": [7, 8, 9]
        }
        """
        let row = try JSONDecoder().decode(WireProjectRow.self, from: Data(json.utf8))
        XCTAssertEqual(row.dir, "/tmp/roll-a")
        XCTAssertEqual(row.summary?.loaded, true)
        XCTAssertEqual(row.summary?.count, 36)
        XCTAssertEqual(row.summary?.edited, 1_700_000_100)
        XCTAssertEqual(row.summary?.info?.name, "Summer")
        XCTAssertEqual(row.summary?.info?.metadata.film_stock, "Portra 400")
        XCTAssertEqual(row.cover_ids, [7, 8, 9])

        let empty = try JSONDecoder().decode(
            WireProjectRow.self,
            from: Data(#"{"dir":"/tmp/roll-b"}"#.utf8))
        XCTAssertNil(empty.summary)
        XCTAssertTrue(empty.cover_ids.isEmpty)
    }

    func testWireSettingsSparseJSONFallsBackToDefaults() throws {
        // Serde `#[serde(default)]` parity: omitted fields take Rust defaults.
        let json = #"{"lut":"Natural","tone_profile":"AllHard","mid_cyan":30,"mid_temp":-20}"#
        let settings = try JSONDecoder().decode(WireSettings.self, from: Data(json.utf8))
        XCTAssertEqual(settings.lut, "Natural")
        XCTAssertEqual(settings.tone_profile, "AllHard")
        XCTAssertEqual(settings.mid_cyan, 30)
        XCTAssertEqual(settings.mid_temp, -20)
        XCTAssertEqual(settings.mid_tint, 0)
        XCTAssertEqual(settings.post_saturation, 5)
        XCTAssertEqual(settings.wb_mode, "AutoNeutral")
        XCTAssertEqual(settings.crosstalk_strength, 100)
        XCTAssertTrue(settings.burn.isEmpty)
        XCTAssertTrue(settings.heal.isEmpty)
    }

    func testWireSettingsBurnAndHealStrokeRoundTrip() throws {
        var settings = WireSettings.defaultSettings
        settings.burn = [
            WireBurnStroke(points: [[0.2, 0.3], [0.7, 0.4]], radius: 0.1,
                           feather: 50, flow: 100, ev: 0.8, erase: false),
            WireBurnStroke(points: [[0.6, 0.7]], radius: 0.15,
                           feather: 50, flow: 100, ev: -1.2, erase: false),
        ]
        settings.heal = [
            WireHealSpot(at: [0.5, 0.5], from: [0.4, 0.4], radius: 0.01,
                         mode: "Clone", opacity: 80, path: []),
        ]
        let data = try JSONEncoder().encode(settings)
        let decoded = try JSONDecoder().decode(WireSettings.self, from: data)
        XCTAssertEqual(decoded, settings)
        XCTAssertEqual(decoded.burn.first?.radius, 0.1)
        XCTAssertEqual(decoded.burn.last?.ev, -1.2)
        XCTAssertEqual(decoded.heal.first?.mode, "Clone")
    }

    // MARK: - Preview request

    func testUpdatePreviewRequestEncodesSeparateClippingFlags() throws {
        let req = UpdatePreviewRequest(
            index: 2, dragging: false, cropping: false, before: false, split: false,
            clip_shadows: true, clip_highlights: false, gpu: true, override_settings: nil)
        let data = try JSONEncoder().encode(req)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertEqual(json["clip_shadows"] as? Bool, true)
        XCTAssertEqual(json["clip_highlights"] as? Bool, false)
        XCTAssertNil(json["clip_view"])
    }

    // MARK: - Share export

    @MainActor
    func testShareExportEmitsFilePathsWithoutExportToast() async throws {
        let (bridge, root) = try await makeBridge(openEditor: false)
        let shareDir = root.appendingPathComponent("share", isDirectory: true)
        var ex = WireExportSettings()
        ex.output_dir = shareDir.path
        ex.name_template = "{name}"
        let settings = try XCTUnwrap(bridge.jsonObject(ex))
        XCTAssertTrue(bridge.dispatch([
            "kind": "share_export", "targets": [0], "settings": settings,
        ]))

        var paths: [String]?
        let deadline = Date().addingTimeInterval(30)
        while Date() < deadline && paths == nil {
            bridge.tick(visible: [0], negativesShown: false)
            for event in bridge.takeEvents() where event.kind == "share_exported" {
                XCTAssertNil(event.error)
                paths = event.paths
            }
            if paths == nil { try? await Task.sleep(for: .milliseconds(10)) }
        }
        let exported = try XCTUnwrap(paths, "share_exported event never arrived")
        XCTAssertEqual(exported.count, 1)
        XCTAssertTrue(FileManager.default.fileExists(atPath: exported[0]))
        XCTAssertTrue(exported[0].hasPrefix(shareDir.path))

        let snapshot = try XCTUnwrap(bridge.rollSnapshot())
        XCTAssertFalse(snapshot.export_progress.running)
        XCTAssertTrue(snapshot.toasts.allSatisfy { !$0.text.hasPrefix("Exported") })
        XCTAssertTrue(snapshot.toasts.allSatisfy { $0.reveal == nil })
    }

    // MARK: - Editor snapshot

    @MainActor
    func testEditorSnapshotDecodesFromLiveBridge() async throws {
        let (bridge, _) = try await makeBridge(openEditor: true)

        // Install GPU preview data so the snapshot names live buffers.
        let reply = try XCTUnwrap(bridge.updatePreview(index: 0, gpu: true))
        XCTAssertNotNil(reply.gpu_neg_id)
        XCTAssertNotNil(reply.gpu_view_id)

        let editor = try XCTUnwrap(bridge.editorSnapshot(), "editorSnapshot() returned nil")
        XCTAssertEqual(editor.index, 0)
        XCTAssertEqual(editor.frame.name, "synth.tif")
        XCTAssertTrue(editor.frame.converted)
        XCTAssertFalse(editor.editor_loading)
        XCTAssertNil(editor.editor_error)

        let sourceSize = try XCTUnwrap(editor.source_size)
        XCTAssertEqual(sourceSize.count, 2)
        XCTAssertGreaterThan(sourceSize[0], 0)
        XCTAssertGreaterThan(sourceSize[1], 0)

        XCTAssertEqual(editor.sections.count, 5)
        XCTAssertEqual(editor.hist.count, 3)
        XCTAssertTrue(editor.hist.allSatisfy { $0.count == 256 })
        XCTAssertFalse(editor.hist_frozen)
        XCTAssertFalse(editor.curves.isEmpty)

        // Editor frame settings agree with the roll snapshot's live frame.
        let rollFrame = try XCTUnwrap(bridge.rollSnapshot()?.frames.first)
        XCTAssertEqual(editor.frame.settings, rollFrame.settings)
        XCTAssertEqual(editor.frame.path, rollFrame.path)

        // Spot-healing a frame round-trips through live settings: place a
        // spot, then the snapshot settings must carry exactly one heal spot.
        let placed = bridge.healPlaceSpot(
            index: 0, points: [[0.5, 0.5]], rect: [0, 0, 640, 480],
            radius: 0.01, opacity: 100, mode: "Heal")
        XCTAssertEqual(placed?.index, 0)
        XCTAssertEqual(placed?.selected, 0)
        let afterHeal = try XCTUnwrap(bridge.rollSnapshot()?.frames.first?.settings.heal)
        XCTAssertEqual(afterHeal.count, 1)
        XCTAssertEqual(afterHeal.first?.at.first ?? -1, Float(0.5), accuracy: 1e-4)
    }

    // MARK: - Tool log-scale sizes

    private func assertLogScaleRoundTrip(sizeOf: (Float) -> Float, radiusOf: (Float) -> Float,
                                         minRadius: Float, maxRadius: Float,
                                         sampleRadii: [Float], file: StaticString = #filePath,
                                         line: UInt = #line)
    {
        for radius in sampleRadii {
            let size = sizeOf(radius)
            XCTAssertTrue((1...100).contains(size), "size \(size) for radius \(radius)", file: file, line: line)
            let roundTripped = radiusOf(size)
            XCTAssertEqual(roundTripped, radius, accuracy: max(radius * 1e-3, 1e-9),
                           "roundtrip \(radius) -> \(size) -> \(roundTripped)", file: file, line: line)
        }
        XCTAssertEqual(sizeOf(minRadius), 1, accuracy: 1e-3, file: file, line: line)
        XCTAssertEqual(sizeOf(maxRadius), 100, accuracy: 1e-3, file: file, line: line)
        XCTAssertEqual(radiusOf(1), minRadius, accuracy: max(minRadius * 1e-3, 1e-9), file: file, line: line)
        XCTAssertEqual(radiusOf(100), maxRadius, accuracy: max(maxRadius * 1e-3, 1e-9), file: file, line: line)
        // Monotonic: larger radius -> larger slider size.
        let sizes = sampleRadii.map(sizeOf)
        XCTAssertEqual(sizes, sizes.sorted(), "log size must be monotonic", file: file, line: line)
    }

    func testHealToolStateLogScaleRoundTrip() {
        // Rust bounds: src/session/tools/heal.rs (MIN 0.0008, MAX 0.08).
        XCTAssertEqual(HealToolState.minRadius, 0.0008)
        XCTAssertEqual(HealToolState.maxRadius, 0.08)
        XCTAssertEqual(HealToolState.sizeStep, 1.2)
        XCTAssertEqual(HealToolState().radius, 0.006)
        assertLogScaleRoundTrip(
            sizeOf: HealToolState.sizeOf, radiusOf: HealToolState.radiusOf,
            minRadius: HealToolState.minRadius, maxRadius: HealToolState.maxRadius,
            sampleRadii: [HealToolState.minRadius, 0.006, 0.02, HealToolState.maxRadius])
    }

    func testBurnToolStateLogScaleRoundTrip() {
        // Rust bounds: src/session/tools/burn.rs (MIN 0.004, MAX 0.3).
        XCTAssertEqual(BurnToolState.minRadius, 0.004)
        XCTAssertEqual(BurnToolState.maxRadius, 0.3)
        XCTAssertEqual(BurnToolState.sizeStep, 1.2)
        XCTAssertEqual(BurnToolState().radius, 0.03)
        assertLogScaleRoundTrip(
            sizeOf: BurnToolState.sizeOf, radiusOf: BurnToolState.radiusOf,
            minRadius: BurnToolState.minRadius, maxRadius: BurnToolState.maxRadius,
            sampleRadii: [BurnToolState.minRadius, 0.03, 0.1, BurnToolState.maxRadius])
    }
}

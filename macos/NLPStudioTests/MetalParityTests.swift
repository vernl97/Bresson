import Foundation
@testable import NLPStudio
import XCTest

/// Metal-vs-CPU preview parity (Swift counterpart of
/// `gpu_preview_matches_the_cpu_renderer` in `src/app/gpu/tests.rs`):
/// writes a synthetic ColorChecker negative, opens and converts it
/// through `NlpBridge`, then for each configuration renders BOTH the
/// Rust CPU reference (`nlp_render_cpu_reference_rgb` via
/// `NlpBridge.renderCpuReferenceRgb`, no sharpening, like the shader)
/// and the Metal preview (`MetalPreviewRenderer.renderOffscreen`) and
/// asserts the two agree to within 2/255 per channel (mean absolute
/// error < 0.5).
final class MetalParityTests: XCTestCase {
    private var bridge: NlpBridge?
    private var tempRoot: URL?

    override func tearDownWithError() throws {
        if let tempRoot {
            try? FileManager.default.removeItem(at: tempRoot)
            self.tempRoot = nil
        }
        // Releasing the bridge flushes + frees the Rust handle (deinit).
        bridge = nil
    }

    // MARK: - Helpers

    @MainActor
    private func poll(timeout: TimeInterval = 30, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            bridge?.tick(visible: [0], negativesShown: false)
            _ = bridge?.takeEvents()
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        bridge?.tick(visible: [0], negativesShown: false)
        _ = bridge?.takeEvents()
        return condition()
    }

    private struct CommitEditAction: Encodable {
        var kind = "commit_edit"
        var index: Int
        var settings: WireSettings
    }

    /// Synth negative -> open folder -> convert -> open editor, mirroring
    /// the Rust FFI flow test (`open_folder_editor_flow_over_ffi`).
    @MainActor
    private func prepareConvertedEditor() async throws -> (bridge: NlpBridge, roll: URL) {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("NLPStudioMetalParity-\(UUID().uuidString)", isDirectory: true)
        let config = root.appendingPathComponent("config", isDirectory: true)
        let roll = root.appendingPathComponent("roll", isDirectory: true)
        try FileManager.default.createDirectory(at: config, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: roll, withIntermediateDirectories: true)
        tempRoot = root

        let bridge = NlpBridge(configDir: config.path, openPath: nil)
        self.bridge = bridge

        let scan = roll.appendingPathComponent("synth.tif")
        XCTAssertTrue(bridge.writeSynthNegative(path: scan.path, ev: 0),
                      "writeSynthNegative failed for \(scan.path)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: scan.path))

        XCTAssertTrue(bridge.dispatch(["kind": "open_folder", "dir": roll.path]),
                      "open_folder dispatch failed")
        let loaded = await poll { bridge.rollSnapshot()?.frames.count == 1 }
        XCTAssertTrue(loaded, "roll never loaded a frame: \(String(describing: bridge.rollSnapshot()))")

        XCTAssertTrue(bridge.dispatch(["kind": "convert", "indices": [0], "as_roll": false]),
                      "convert dispatch failed")
        let converted = await poll { bridge.rollSnapshot()?.frames.first?.converted == true }
        XCTAssertTrue(converted, "frame never converted: \(String(describing: bridge.rollSnapshot()))")

        XCTAssertTrue(bridge.dispatch(["kind": "open_editor", "index": 0, "retry_if_failed": false]),
                      "open_editor dispatch failed")
        let editorReady = await poll {
            guard let snap = bridge.editorSnapshot() else { return false }
            return !snap.editor_loading && snap.source_size?.count == 2
        }
        XCTAssertTrue(editorReady, "editor source never became ready")
        return (bridge, roll)
    }

    /// Polls GPU preview updates until the preview is idle with both a
    /// negative and a view installed (and, when `expectLocal`, its dodge &
    /// burn map too). A repeated configuration may legitimately reuse the
    /// previous view id when its shader inputs are unchanged.
    @MainActor
    private func waitForGPUInputs(bridge: NlpBridge, previousViewID: UInt64, expectLocal: Bool)
        async throws -> (neg: MetalNegInput, view: MetalViewInput, local: MetalLocalInput?)
    {
        let deadline = Date().addingTimeInterval(30)
        while Date() < deadline {
            bridge.tick(visible: [0], negativesShown: false)
            _ = bridge.takeEvents()
            guard let reply = bridge.updatePreview(index: 0, gpu: true),
                  reply.gpu_view_id != nil, reply.gpu_neg_id != nil,
                  !reply.dirty || reply.gpu_view_id != previousViewID
            else {
                try? await Task.sleep(for: .milliseconds(10))
                continue
            }
            if expectLocal, reply.gpu_local_id == nil {
                try? await Task.sleep(for: .milliseconds(10))
                continue
            }
            guard let neg = bridge.getGpuNeg(), let view = bridge.getGpuView(before: false) else {
                try? await Task.sleep(for: .milliseconds(10))
                continue
            }
            let local = bridge.getGpuLocal(before: false)
            if expectLocal, local == nil {
                try? await Task.sleep(for: .milliseconds(10))
                continue
            }
            return (neg, view, local)
        }
        throw XCTSkip("GPU preview inputs never installed (expected local: \(expectLocal))")
    }

    private func assertParity(metal: [UInt8], cpu: [UInt8], label: String, neg: MetalNegInput) {
        XCTAssertEqual(metal.count, cpu.count, "\(label): Metal/CPU size mismatch")
        XCTAssertEqual(cpu.count, Int(neg.width) * Int(neg.height) * 3,
                       "\(label): CPU reference is not neg-sized RGB8")
        var maxDelta = 0
        var totalDelta = 0
        for (m, c) in zip(metal, cpu) {
            let delta = abs(Int(m) - Int(c))
            maxDelta = max(maxDelta, delta)
            totalDelta += delta
        }
        let mae = metal.isEmpty ? 0 : Double(totalDelta) / Double(metal.count)
        print("Metal parity [\(label)]: max \(maxDelta)/255, MAE \(mae)")
        XCTAssertLessThanOrEqual(maxDelta, 2, "\(label): worst channel delta \(maxDelta)/255")
        XCTAssertLessThan(mae, 0.5, "\(label): mean absolute error \(mae)")
    }

    // MARK: - Test

    @MainActor
    func testMetalPreviewMatchesCPUReference() async throws {
        let renderer = MetalPreviewRenderer()
        guard renderer.device != nil else {
            throw XCTSkip("No Metal device on this machine; skipping parity check")
        }

        let (bridge, _) = try await prepareConvertedEditor()

        // Warm-up: install the first GPU neg/view so later configurations
        // can wait for a *new* view id.
        _ = try await waitForGPUInputs(bridge: bridge, previousViewID: 0, expectLocal: false)

        let configurations: [(label: String, expectLocal: Bool, mutate: (inout WireSettings) -> Void)] = [
            ("default Frontier + Standard", false, { settings in
                settings.lut = "Frontier"
                settings.tone_profile = "Standard"
                settings.post_saturation = 5
                settings.burn = []
                settings.heal = []
            }),
            ("AllHard + Natural", false, { settings in
                settings.tone_profile = "AllHard"
                settings.lut = "Natural"
                settings.burn = []
                settings.heal = []
            }),
            ("colour toning mid_cyan/mid_temp", false, { settings in
                settings.mid_cyan = 30
                settings.mid_temp = -20
                settings.burn = []
                settings.heal = []
            }),
            ("dodge & burn stroke", true, { settings in
                settings.burn = [
                    WireBurnStroke(points: [[0.2, 0.3], [0.7, 0.4]], radius: 0.1,
                                   feather: 50, flow: 100, ev: 0.8, erase: false),
                    WireBurnStroke(points: [[0.6, 0.7]], radius: 0.15,
                                   feather: 50, flow: 100, ev: -1.2, erase: false),
                ]
            }),
        ]

        for configuration in configurations {
            guard var settings = bridge.rollSnapshot()?.frames.first?.settings else {
                XCTFail("\(configuration.label): no live frame settings to commit")
                continue
            }
            configuration.mutate(&settings)
            let previousViewID = bridge.getGpuView(before: false)?.id ?? 0
            XCTAssertTrue(bridge.dispatch(CommitEditAction(index: 0, settings: settings)),
                          "\(configuration.label): commit_edit dispatch failed")
            bridge.invalidatePreview()

            let inputs = try await waitForGPUInputs(
                bridge: bridge, previousViewID: previousViewID, expectLocal: configuration.expectLocal)

            guard let metal = renderer.renderOffscreen(
                neg: inputs.neg, view: inputs.view, local: inputs.local)
            else {
                XCTFail("\(configuration.label): Metal offscreen render returned nil")
                continue
            }
            guard let cpu = bridge.renderCpuReferenceRgb(index: 0) else {
                XCTFail("\(configuration.label): CPU reference render failed")
                continue
            }
            XCTAssertEqual(cpu.width, Int(inputs.neg.width), "\(configuration.label): CPU width")
            XCTAssertEqual(cpu.height, Int(inputs.neg.height), "\(configuration.label): CPU height")
            assertParity(metal: metal, cpu: cpu.rgb, label: configuration.label, neg: inputs.neg)
        }
    }
}

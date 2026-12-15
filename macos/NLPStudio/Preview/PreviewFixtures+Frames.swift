import SwiftUI

extension PreviewFixtures {
    // MARK: - Frames, roll, editor

    static func sampleFrame(
        index: Int, name: String? = nil, converted: Bool = true, flag: WireFlag = .none
    ) -> WireFrameSummary {
        var f = WireFrameSummary()
        let fileName = name ?? String(format: "Portra400_%02d.tif", index + 1)
        f.path = "/Users/preview/Photos/SummerRoll/\(fileName)"
        f.name = fileName
        f.flag = flag
        f.settings = converted ? sampleSettings : WireSettings()
        f.metadata = sampleMetadata
        f.converted = converted
        f.is_roll = index % 5 != 4
        f.auto = "off"
        f.thumb_id = UInt64(100 + index)
        f.thumb_neg_id = UInt64(200 + index)
        return f
    }

    static func sampleFrames(count: Int = 12) -> [WireFrameSummary] {
        (0..<count).map { index in
            let flag: WireFlag = index == 1 || index == 4 ? .pick : (index == 6 ? .reject : .none)
            let converted = index != 5
            return sampleFrame(index: index, converted: converted, flag: flag)
        }
    }

    static func rollSnapshot(
        frames: [WireFrameSummary]? = nil, view: String = "roll"
    ) -> WireRollSnapshot {
        let frames = frames ?? sampleFrames()
        var snap = WireRollSnapshot()
        snap.revision = 42
        snap.screen = view
        snap.view = view
        snap.folder = "/Users/preview/Photos/SummerRoll"
        snap.roll_name = "Portra 400 — Summer"
        snap.frames = frames
        snap.shown = Array(frames.indices)
        snap.selected = []
        snap.anchor = nil
        snap.active = frames.isEmpty ? nil : 0
        snap.filter = "all"
        let picks = frames.filter { $0.flag == .pick }.count
        let rejects = frames.filter { $0.flag == .reject }.count
        snap.filter_counts = [frames.count, picks, rejects]
        snap.export_label = "Export"
        snap.has_clipboard = true
        snap.roll_pass = "done"
        snap.roll_info = sampleRollInfo
        snap.defaults = sampleDefaults
        snap.projects = sampleProjects()
        return snap
    }

    static var sampleRollInfo: WireRollInfo {
        var info = WireRollInfo()
        info.name = "Portra 400 — Summer"
        info.date = "2026-06"
        info.metadata = sampleMetadata
        info.notes = "Scanned at home with a Nikon Coolscan"
        info.created = 1_750_000_000
        return info
    }

    static var sampleDefaults: WireDefaultsSummary {
        var d = WireDefaultsSummary()
        d.settings = sampleSettings
        d.export = sampleExport
        d.presets = []
        d.last_folder = "/Users/preview/Photos/SummerRoll"
        return d
    }

    static func sampleProjects(_ count: Int = 4) -> [WireProjectRow] {
        let names = ["Portra 400 — Summer", "Lisbon 35mm", "Ilford HP5 — Studio", "Kyoto Night"]
        let stocks = ["Kodak Portra 400", "Kodak Gold 200", "Ilford HP5 Plus", "Fujifilm Superia 800"]
        return (0..<count).map { i in
            var row = WireProjectRow()
            row.dir = "/Users/preview/Photos/\(names[i].replacingOccurrences(of: " ", with: "-"))"
            var summary = WireRollSummary()
            summary.loaded = true
            summary.exists = true
            summary.count = 12 + i * 6
            summary.edited = 1_750_000_000 + UInt64(i * 86_400)
            var info = WireRollInfo()
            info.name = names[i]
            info.date = "2026-0\(i + 4)"
            var meta = sampleMetadata
            meta.film_stock = stocks[i]
            info.metadata = meta
            info.notes = ""
            info.created = 1_750_000_000
            summary.info = info
            row.summary = summary
            row.cover_ids = [UInt64(300 + i * 2), UInt64(301 + i * 2)]
            return row
        }
    }

    static func editorSnapshot(
        frame: WireFrameSummary, converted: Bool = true, loading: Bool = false,
        error: String? = nil, analysisStale: Bool = false
    ) -> WireEditorSnapshot {
        var ed = WireEditorSnapshot()
        ed.revision = 42
        ed.index = 0
        ed.frame = frame
        ed.sections = [
            section("basic", "Basic"),
            section("tone", "Tone", modified: true),
            section("white_balance", "White Balance"),
            section("print_character", "Print Character"),
            section("colour", "Colour", modified: true),
        ]
        ed.hist = sampleHistogram
        ed.hist_frozen = false
        ed.curves = sampleCurves
        ed.preview_size = [720, 480]
        ed.source_size = [1440, 960]
        ed.full_size = [6000, 4000]
        ed.analysis_stale = analysisStale
        ed.has_roll = true
        ed.editor_loading = loading
        ed.editor_error = error
        ed.can_reset = converted
        ed.can_undo = converted
        ed.can_redo = false
        ed.can_paste_prev = converted
        ed.defaults = sampleDefaults
        return ed
    }

    private static func section(
        _ key: String, _ title: String, modified: Bool = false
    ) -> WireSectionState {
        var state = WireSectionState()
        state.section = key
        state.title = title
        state.modified = modified
        return state
    }
}

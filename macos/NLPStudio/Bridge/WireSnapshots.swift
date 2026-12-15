import Foundation

/// Rust `Progress` (src/session/types.rs): a count over a batch.
struct WireProgress: Codable, Equatable, Sendable {
    var total: Int = 0
    var done: Int = 0

    var running: Bool { done < total }
    var fraction: Double { Double(min(done, total)) / Double(max(total, 1)) }
}

extension WireProgress {
    /// Tolerant decode: absent keys fall back to zero.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        total = try c.decodeIfPresent(Int.self, forKey: .total) ?? d.total
        done = try c.decodeIfPresent(Int.self, forKey: .done) ?? d.done
    }
}

/// Rust `RollSnapshot` (snapshot.rs), trimmed to what the editor renders.
/// Extra Rust fields (projects, dialogs, ...) are ignored.
struct WireRollSnapshot: Codable, Equatable, Sendable {
    var revision: UInt64 = 0
    var screen: String = "welcome"
    var view: String = "folder"
    var folder: String? = nil
    var roll_name: String? = nil
    var single_mode: Bool = false
    var rejects_skipped: Int = 0
    var frames: [WireFrameSummary] = []
    var shown: [Int] = []
    var selected: [Int] = []
    var anchor: Int? = nil
    var active: Int? = nil
    var filter: String = "all"
    var filter_counts: [Int] = [0, 0, 0]
    var export_label: String = "Export"
    var has_clipboard: Bool = false
    var busy: Int = 0
    var auto_busy: Bool = false
    var auto_pending: Bool = false
    var film_dialog_pending: Bool = false
    var auto_progress: WireProgress = WireProgress()
    var roll_pass: String = "waiting"
    var exposure_note: Double? = nil
    var export_progress: WireProgress = WireProgress()
    var toasts: [WireToast] = []
    var convert_dialog: WireConvertDialog? = nil
    var export_targets: [Int]? = nil
    var exposure_prompt: WireExposurePrompt? = nil
    var roll_info: WireRollInfo? = nil
    var projects: [WireProjectRow] = []
    var defaults: WireDefaultsSummary = WireDefaultsSummary()
    var has_modal: Bool = false
}

extension WireRollSnapshot {
    /// Tolerant decode: every field falls back to its default.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        revision = try c.decodeIfPresent(UInt64.self, forKey: .revision) ?? d.revision
        screen = try c.decodeIfPresent(String.self, forKey: .screen) ?? d.screen
        view = try c.decodeIfPresent(String.self, forKey: .view) ?? d.view
        folder = try c.decodeIfPresent(String.self, forKey: .folder)
        roll_name = try c.decodeIfPresent(String.self, forKey: .roll_name)
        single_mode = try c.decodeIfPresent(Bool.self, forKey: .single_mode) ?? d.single_mode
        rejects_skipped = try c.decodeIfPresent(Int.self, forKey: .rejects_skipped) ?? d.rejects_skipped
        frames = try c.decodeIfPresent([WireFrameSummary].self, forKey: .frames) ?? d.frames
        shown = try c.decodeIfPresent([Int].self, forKey: .shown) ?? d.shown
        selected = try c.decodeIfPresent([Int].self, forKey: .selected) ?? d.selected
        anchor = try c.decodeIfPresent(Int.self, forKey: .anchor)
        active = try c.decodeIfPresent(Int.self, forKey: .active)
        filter = try c.decodeIfPresent(String.self, forKey: .filter) ?? d.filter
        filter_counts = try c.decodeIfPresent([Int].self, forKey: .filter_counts) ?? d.filter_counts
        export_label = try c.decodeIfPresent(String.self, forKey: .export_label) ?? d.export_label
        has_clipboard = try c.decodeIfPresent(Bool.self, forKey: .has_clipboard) ?? d.has_clipboard
        busy = try c.decodeIfPresent(Int.self, forKey: .busy) ?? d.busy
        auto_busy = try c.decodeIfPresent(Bool.self, forKey: .auto_busy) ?? d.auto_busy
        auto_pending = try c.decodeIfPresent(Bool.self, forKey: .auto_pending) ?? d.auto_pending
        film_dialog_pending = try c.decodeIfPresent(Bool.self, forKey: .film_dialog_pending) ?? d.film_dialog_pending
        auto_progress = try c.decodeIfPresent(WireProgress.self, forKey: .auto_progress) ?? d.auto_progress
        roll_pass = try c.decodeIfPresent(String.self, forKey: .roll_pass) ?? d.roll_pass
        exposure_note = try c.decodeIfPresent(Double.self, forKey: .exposure_note)
        export_progress = try c.decodeIfPresent(WireProgress.self, forKey: .export_progress) ?? d.export_progress
        toasts = try c.decodeIfPresent([WireToast].self, forKey: .toasts) ?? d.toasts
        convert_dialog = try c.decodeIfPresent(WireConvertDialog.self, forKey: .convert_dialog)
        export_targets = try c.decodeIfPresent([Int].self, forKey: .export_targets)
        exposure_prompt = try c.decodeIfPresent(WireExposurePrompt.self, forKey: .exposure_prompt)
        roll_info = try c.decodeIfPresent(WireRollInfo.self, forKey: .roll_info)
        projects = try c.decodeIfPresent([WireProjectRow].self, forKey: .projects) ?? d.projects
        defaults = try c.decodeIfPresent(WireDefaultsSummary.self, forKey: .defaults) ?? d.defaults
        has_modal = try c.decodeIfPresent(Bool.self, forKey: .has_modal) ?? d.has_modal
    }
}

/// Rust `EditorSnapshot` (snapshot.rs).
struct WireEditorSnapshot: Codable, Equatable, Sendable {
    var revision: UInt64 = 0
    var index: Int = 0
    var frame: WireFrameSummary = WireFrameSummary()
    var sections: [WireSectionState] = []
    var hist: [[UInt32]] = []
    var hist_frozen: Bool = false
    var curves: [[Float]] = []
    var preview_size: [Int]? = nil
    var source_size: [Int]? = nil
    var full_size: [Int]? = nil
    var analysis_stale: Bool = false
    var has_roll: Bool = false
    var editor_loading: Bool = false
    var editor_error: String? = nil
    var can_reset: Bool = false
    var can_undo: Bool = false
    var can_redo: Bool = false
    var gpu_neg_id: UInt64? = nil
    var gpu_view_id: UInt64? = nil
    var gpu_before_id: UInt64? = nil
    var gpu_local_id: UInt64? = nil
    var can_paste_prev: Bool = false
    var defaults: WireDefaultsSummary = WireDefaultsSummary()
}

extension WireEditorSnapshot {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        revision = try c.decodeIfPresent(UInt64.self, forKey: .revision) ?? d.revision
        index = try c.decodeIfPresent(Int.self, forKey: .index) ?? d.index
        frame = try c.decodeIfPresent(WireFrameSummary.self, forKey: .frame) ?? d.frame
        sections = try c.decodeIfPresent([WireSectionState].self, forKey: .sections) ?? d.sections
        hist = try c.decodeIfPresent([[UInt32]].self, forKey: .hist) ?? d.hist
        hist_frozen = try c.decodeIfPresent(Bool.self, forKey: .hist_frozen) ?? d.hist_frozen
        curves = try c.decodeIfPresent([[Float]].self, forKey: .curves) ?? d.curves
        preview_size = try c.decodeIfPresent([Int].self, forKey: .preview_size)
        source_size = try c.decodeIfPresent([Int].self, forKey: .source_size)
        full_size = try c.decodeIfPresent([Int].self, forKey: .full_size)
        analysis_stale = try c.decodeIfPresent(Bool.self, forKey: .analysis_stale) ?? d.analysis_stale
        has_roll = try c.decodeIfPresent(Bool.self, forKey: .has_roll) ?? d.has_roll
        editor_loading = try c.decodeIfPresent(Bool.self, forKey: .editor_loading) ?? d.editor_loading
        editor_error = try c.decodeIfPresent(String.self, forKey: .editor_error)
        can_reset = try c.decodeIfPresent(Bool.self, forKey: .can_reset) ?? d.can_reset
        can_undo = try c.decodeIfPresent(Bool.self, forKey: .can_undo) ?? d.can_undo
        can_redo = try c.decodeIfPresent(Bool.self, forKey: .can_redo) ?? d.can_redo
        gpu_neg_id = try c.decodeIfPresent(UInt64.self, forKey: .gpu_neg_id)
        gpu_view_id = try c.decodeIfPresent(UInt64.self, forKey: .gpu_view_id)
        gpu_before_id = try c.decodeIfPresent(UInt64.self, forKey: .gpu_before_id)
        gpu_local_id = try c.decodeIfPresent(UInt64.self, forKey: .gpu_local_id)
        can_paste_prev = try c.decodeIfPresent(Bool.self, forKey: .can_paste_prev) ?? d.can_paste_prev
        defaults = try c.decodeIfPresent(WireDefaultsSummary.self, forKey: .defaults) ?? d.defaults
    }
}

/// One entry of a `nlp_presets_json()` enum list. The Rust side sends
/// bare variant-name strings (`"Standard"`); crosstalk profiles send
/// `{"id": ..., "name": ...}`. Both decode to `value`/`label`, and the
/// object form (`{"value": ..., "label": ...}`) round-trips too.
struct WirePresetChoice: Codable, Equatable, Hashable, Sendable {
    var value: String
    var label: String

    init(value: String, label: String? = nil) {
        self.value = value
        self.label = label ?? value
    }

    init(from decoder: Decoder) throws {
        if let raw = try? String(from: decoder) {
            value = raw
            label = raw
            return
        }
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let v = try c.decodeIfPresent(String.self, forKey: .value)
            ?? c.decodeIfPresent(String.self, forKey: .id) ?? ""
        value = v
        label = try c.decodeIfPresent(String.self, forKey: .label)
            ?? c.decodeIfPresent(String.self, forKey: .name) ?? v
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(value, forKey: .value)
        try c.encode(label, forKey: .label)
    }

    enum CodingKeys: String, CodingKey { case value, label, id, name }
}

extension WirePresetChoice {
    /// Crosstalk-profile wire shape (`{"id": ..., "name": ...}`) aliases.
    var id: String { value }
    var name: String { label }
}

/// `nlp_presets_json()` (src/ffi/dispatch.rs): exact keys.
struct WirePresetsCatalog: Codable, Equatable, Sendable {
    var tone_profiles: [WirePresetChoice] = []
    var wb_modes: [WirePresetChoice] = []
    var luts: [WirePresetChoice] = []
    var color_models: [WirePresetChoice] = []
    var sources: [WirePresetChoice] = []
    var image_types: [WirePresetChoice] = []
    var film_bases: [WirePresetChoice] = []
    var roll_modes: [WirePresetChoice] = []
    var crop_aspects: [WirePresetChoice] = []
    var export_formats: [WirePresetChoice] = []
    var output_spaces: [WirePresetChoice] = []
    var placements: [WirePresetChoice] = []
    var sharpenings: [WirePresetChoice] = []
    var film_stocks: [WirePresetChoice] = []
    var crosstalk_profiles: [WirePresetChoice] = []
    var builtin_export_presets: [WireExportPreset] = []
}

extension WirePresetsCatalog {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func list(_ k: CodingKeys) throws -> [WirePresetChoice] {
            try c.decodeIfPresent([WirePresetChoice].self, forKey: k) ?? []
        }
        tone_profiles = try list(.tone_profiles)
        wb_modes = try list(.wb_modes)
        luts = try list(.luts)
        color_models = try list(.color_models)
        sources = try list(.sources)
        image_types = try list(.image_types)
        film_bases = try list(.film_bases)
        roll_modes = try list(.roll_modes)
        crop_aspects = try list(.crop_aspects)
        export_formats = try list(.export_formats)
        output_spaces = try list(.output_spaces)
        placements = try list(.placements)
        sharpenings = try list(.sharpenings)
        film_stocks = try list(.film_stocks)
        crosstalk_profiles = try list(.crosstalk_profiles)
        builtin_export_presets = try c.decodeIfPresent([WireExportPreset].self, forKey: .builtin_export_presets) ?? []
    }
}

/// `nlp_readout_json` reply (`rgb` arrives as 0...255 numbers).
struct WireReadout: Codable, Equatable, Sendable {
    var text: String = ""
    var rgb: [Float] = []
    var density: [Float]? = nil
}

/// `nlp_update_preview_json` reply (src/ffi/preview.rs).
struct WirePreviewUpdateReply: Codable, Equatable, Sendable {
    var dirty: Bool = false
    var gpu_neg_id: UInt64? = nil
    var gpu_view_id: UInt64? = nil
    var gpu_before_id: UInt64? = nil
    var gpu_local_id: UInt64? = nil
    var cpu_preview_id: UInt64? = nil
    var cpu_before_id: UInt64? = nil
    var clip_id: UInt64? = nil
    var size: [Int]? = nil
}

/// One `SessionEvent` (src/session/events.rs); absent fields are `nil`.
struct WireSessionEvent: Codable, Equatable, Sendable {
    var kind: String = ""
    var path: String? = nil
    var negative: Bool? = nil
    var image_id: UInt64? = nil
    var width: Int? = nil
    var height: Int? = nil
    var dir: String? = nil
    var image_ids: [UInt64]? = nil
    var retry_load: Bool? = nil
    var ok: Bool? = nil
    var error: String? = nil
    var reset: Bool? = nil
    var index: Int? = nil
    var paths: [String]? = nil
}

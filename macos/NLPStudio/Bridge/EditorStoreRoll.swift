import Foundation

/// Roll View intents: selection, filtering, batch actions and Quick Look.
/// Drives `RollGridView` from the roll snapshot and dispatches session actions.
extension EditorStore {
    // MARK: Snapshot helpers

    var rollSelectedSet: Set<Int> {
        Set(roll?.selected ?? [])
    }

    /// Picks, unflagged and rejected counts, plus the total frame count.
    var rollFilterCounts: (all: Int, picks: Int, unflagged: Int, rejected: Int) {
        let all = roll?.frames.count ?? 0
        let counts = roll?.filter_counts ?? []
        func at(_ i: Int) -> Int { counts.indices.contains(i) ? counts[i] : 0 }
        return (all, at(0), at(1), at(2))
    }

    // MARK: Navigation

    func leaveEditor() {
        quickLookIndex = nil
        send("leave_editor")
    }

    func setFilter(_ filter: String) {
        send("set_filter", ["filter": filter])
    }

    /// Replace the selection, active frame and anchor; nil keys are omitted.
    func setSelection(_ indices: [Int], active: Int?, anchor: Int?) {
        var action: [String: Any] = ["indices": indices]
        if let active { action["active"] = active }
        if let anchor { action["anchor"] = anchor }
        send("set_selection", action)
    }

    /// Click semantics for the roll grid: plain click replaces, command
    /// toggles one frame, shift extends from the anchor (unless combined
    /// with command, which adds the range to the existing selection).
    func selectFrameInGrid(_ index: Int, shift: Bool, command: Bool) {
        let order = roll?.shown ?? []
        guard let hit = order.firstIndex(of: index) else { return }
        var selected = Set(roll?.selected ?? [])
        var anchor = roll?.anchor

        if shift {
            let a = anchor ?? index
            let start = order.firstIndex(of: a) ?? 0
            let (lo, hi) = (min(start, hit), max(start, hit))
            if !command { selected.removeAll() }
            selected.formUnion(order[lo...hi])
        } else if command {
            if selected.remove(index) == nil { selected.insert(index) }
            anchor = index
        } else {
            selected = [index]
            anchor = index
        }

        setSelection(Array(selected).sorted(), active: index, anchor: anchor)
    }

    func selectAllShown() {
        send("select_all_shown")
    }

    func clearSelection() {
        send("clear_selection")
    }

    /// Arrow-key navigation through the shown frames, laid out in
    /// `gridColumns` columns. Shift extends from the anchor.
    func moveGridSelection(dx: Int, dy: Int, extend: Bool) {
        let order = roll?.shown ?? []
        let count = order.count
        guard count > 0, dx != 0 || dy != 0 else { return }
        let cols = max(1, gridColumns)

        let selected = Set(roll?.selected ?? [])
        let current = roll?.active.flatMap { selected.contains($0) ? $0 : nil }
            ?? roll?.selected.last
        let position = current.flatMap { order.firstIndex(of: $0) }

        let nextPos: Int
        if let position {
            if dx != 0 {
                nextPos = min(max(position + dx, 0), count - 1)
            } else {
                let row = position / cols
                let col = position % cols
                let targetRow = row + dy
                let rowStart = targetRow * cols
                if targetRow < 0 || rowStart >= count {
                    nextPos = position
                } else {
                    let rowCount = min(cols, count - rowStart)
                    nextPos = rowStart + min(col, rowCount - 1)
                }
            }
        } else {
            nextPos = 0
        }

        let next = order[nextPos]
        if extend {
            let a = roll?.anchor ?? next
            let anchorPos = order.firstIndex(of: a) ?? nextPos
            let (lo, hi) = (min(anchorPos, nextPos), max(anchorPos, nextPos))
            setSelection(Array(order[lo...hi]), active: next, anchor: a)
        } else {
            setSelection([next], active: next, anchor: next)
        }
        if quickLookIndex != nil { quickLookIndex = next }
    }

    // MARK: Flags & batch actions

    func flagFrames(_ indices: [Int], flag: WireFlag) {
        send("set_flag", ["indices": indices, "flag": flag.rawValue])
    }

    func flagSelection(_ flag: WireFlag) {
        send("flag_selection", ["flag": flag.rawValue])
    }

    /// True when every selected frame already carries `flag`.
    func selectionHasFlag(_ flag: WireFlag) -> Bool {
        guard flag != .none else { return false }
        let indices = roll?.selected ?? []
        guard !indices.isEmpty else { return false }
        let frames = roll?.frames ?? []
        return indices.allSatisfy { frames.indices.contains($0) && frames[$0].flag == flag }
    }

    /// Apply `flag` to the selection, or clear it when the selection is
    /// already entirely flagged that way (so pressing again undoes it).
    func toggleSelectionFlag(_ flag: WireFlag) {
        guard flag != .none else {
            flagSelection(.none)
            return
        }
        flagSelection(selectionHasFlag(flag) ? .none : flag)
    }

    func rotateFrames(_ indices: [Int], clockwise: Bool) {
        send("rotate_frames", ["indices": indices, "clockwise": clockwise])
        // Rotation dirties the thumbnails; nothing else wakes the session to
        // re-render them, so tick now.
        tick()
    }

    /// Rotate the selection, or the active frame when nothing is selected.
    func rotateSelection(clockwise: Bool) {
        let selected = roll?.selected ?? []
        if !selected.isEmpty {
            rotateFrames(selected, clockwise: clockwise)
        } else if let active = roll?.active {
            rotateFrames([active], clockwise: clockwise)
        }
    }

    func detectFrames(_ indices: [Int]) {
        send("detect_frames", ["indices": indices])
    }

    func unconvertFrames(_ indices: [Int]) {
        send("unconvert", ["indices": indices])
    }

    func openConvertFor(_ indices: [Int]) {
        send("open_convert_for", ["targets": indices])
    }

    /// Roll batch targets: the selection if any, otherwise every shown frame.
    var rollConvertTargets: [Int] {
        guard let roll else { return [] }
        return roll.selected.isEmpty ? roll.shown : roll.selected
    }

    var hasRollConvertTargets: Bool {
        guard let roll else { return false }
        return !roll.selected.isEmpty || !roll.shown.isEmpty
    }

    func openExportFor(_ indices: [Int]) {
        send("open_export_dialog", ["targets": indices])
    }

    func makeContactSheet() {
        let targets = exportTargets()
        guard !targets.isEmpty else { return }
        send("make_contact_sheet", ["indices": targets])
    }

    func stopAutoConvert() {
        send("stop_auto")
    }

    func dismissExposureNote() {
        send("dismiss_exposure_note")
    }

    /// Re-convert the whole roll once the exposure variance note is accepted.
    func reconvertRollWithExposureData() {
        send("dismiss_exposure_note")
        let all = Array(roll?.frames.indices ?? 0..<0)
        if !all.isEmpty {
            send("convert", ["indices": all, "as_roll": true])
        }
    }

    // MARK: Quick Look

    /// Toggle Quick Look at the lead selected frame, or the first shown one.
    func toggleQuickLook() {
        if quickLookIndex != nil {
            quickLookIndex = nil
            return
        }
        let order = roll?.shown ?? []
        let selected = Set(roll?.selected ?? [])
        let lead = roll?.active.flatMap { selected.contains($0) ? $0 : nil }
            ?? roll?.selected.first
            ?? order.first
        quickLookIndex = lead
    }

    /// Step Quick Look through the shown frames, selecting what it shows.
    func stepQuickLook(_ delta: Int) {
        guard quickLookIndex != nil, delta != 0 else { return }
        let order = roll?.shown ?? []
        guard !order.isEmpty else { return }
        let current = quickLookIndex.flatMap { order.firstIndex(of: $0) } ?? 0
        let next = order[min(max(current + delta, 0), order.count - 1)]
        quickLookIndex = next
        setSelection([next], active: next, anchor: next)
    }

    /// Open the lead selected frame in the editor.
    func openLeadSelectedInEditor() {
        let selected = Set(roll?.selected ?? [])
        let lead = roll?.active.flatMap { selected.contains($0) ? $0 : nil }
            ?? roll?.selected.first
        guard let lead else { return }
        selectFrame(lead)
    }

    // MARK: Grid display

    func setThumbSize(_ value: Double) {
        thumbSize = min(max(value, minThumbSize), maxThumbSize)
    }

    /// Snap to the thumbnail size for exactly `cols` frames per row
    /// (clamped to the row range feasible at the current width).
    func setRollColumns(_ cols: Int) {
        let target = min(max(cols, minRollColumnCount), maxRollColumnCount)
        setThumbSize(thumbSize(forColumns: target))
    }

    /// One step = exactly one frame per row fewer (zoom in) or more (out).
    func stepRollZoom(zoomIn: Bool) {
        setRollColumns(rollColumnCount + (zoomIn ? -1 : 1))
    }

    /// The grid passes its live width so the zoom range tracks the window:
    /// shrinking clamps oversized thumbnails back to 3 per row, widening
    /// raises undersized ones back to at most 9 per row.
    func setRollGridWidth(_ width: CGFloat) {
        guard width > 0, width != rollGridWidth else { return }
        rollGridWidth = width
        if thumbSize > maxThumbSize { thumbSize = maxThumbSize }
        else if thumbSize < minThumbSize { thumbSize = minThumbSize }
    }

    func toggleShowNegatives() {
        showNegatives.toggle()
        tick()
    }
}

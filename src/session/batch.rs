//! Batch edits on the selection: frame detection, copy/paste of settings,
//! paste to a set of frames and rotation.

use super::Session;
use super::events::SessionEvent;
use super::types::{GridFilter, rotate_insets};
use crate::engine::settings::{CropAspect, Settings, WbMode};
use crate::engine::sidecar::Flag;

impl Session {
    pub fn sel_vec(&self) -> Vec<usize> {
        self.selected.iter().copied().collect()
    }

    pub fn lead_selected(&self) -> Option<usize> {
        self.active
            .filter(|i| self.selected.contains(i))
            .or_else(|| self.selected.first().copied())
    }

    /// Frames the grid shows under the current filter, in roll order.
    pub fn shown_frames(&self) -> Vec<usize> {
        (0..self.frames.len())
            .filter(|&i| match self.filter {
                GridFilter::All => true,
                GridFilter::Picks => self.frames[i].sc.flag == Flag::Pick,
                GridFilter::Unflagged => self.frames[i].sc.flag == Flag::None,
                GridFilter::Rejected => self.frames[i].sc.flag == Flag::Reject,
            })
            .collect()
    }

    /// Picks, unflagged and rejected frames, for the filter tabs.
    pub fn filter_counts(&self) -> (usize, usize, usize) {
        let (mut pick, mut none, mut reject) = (0, 0, 0);
        for f in &self.frames {
            match f.sc.flag {
                Flag::Pick => pick += 1,
                Flag::None => none += 1,
                Flag::Reject => reject += 1,
            }
        }
        (pick, none, reject)
    }

    /// The frames Export and the contact sheet act on: the selection, or else
    /// the frames on show without the rejected ones.
    pub fn export_scope(&self) -> Vec<usize> {
        if !self.selected.is_empty() {
            return self.sel_vec();
        }
        self.shown_frames()
            .into_iter()
            .filter(|&i| self.frames[i].sc.flag != Flag::Reject)
            .collect()
    }

    /// Rejected frames on show that [`Self::export_scope`] leaves out.
    pub fn rejects_skipped(&self) -> usize {
        if !self.selected.is_empty() {
            return 0;
        }
        self.shown_frames()
            .into_iter()
            .filter(|&i| self.frames[i].sc.flag == Flag::Reject)
            .count()
    }

    /// The Export button's label. "All" is only said when it is true.
    pub fn export_label(&self) -> String {
        let n = self.export_scope().len();
        if self.selected.is_empty() {
            match self.filter {
                GridFilter::All if self.rejects_skipped() == 0 => return "Export all".into(),
                GridFilter::Picks => return "Export picks".into(),
                _ => {}
            }
        }
        if n == 0 {
            return "Export".into();
        }
        format!("Export {n}")
    }

    pub fn select_all_shown(&mut self) {
        self.selected = self.shown_frames().into_iter().collect();
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    /// Replace the selection, active frame and anchor, ignoring indices
    /// that are out of bounds for the current roll.
    pub fn set_selection(
        &mut self,
        indices: &[usize],
        active: Option<usize>,
        anchor: Option<usize>,
    ) {
        self.selected = indices
            .iter()
            .copied()
            .filter(|&i| i < self.frames.len())
            .collect();
        self.active = active.filter(|&i| i < self.frames.len());
        self.anchor = anchor.filter(|&i| i < self.frames.len());
    }

    /// Mark frames as picked, rejected or neither (as one undo-free step:
    /// flags are not edits).
    pub fn set_flag(&mut self, idx: &[usize], flag: Flag) {
        for &i in idx {
            if self.frames[i].sc.flag != flag {
                self.frames[i].sc.flag = flag;
                self.mark_frame_dirty(i);
            }
        }
    }

    /// Flag the selection from the keyboard. Where the filter then hides it,
    /// move on to the next frame on show, so culling carries on without a click.
    pub fn flag_selection(&mut self, flag: Flag) {
        let idx = self.sel_vec();
        let before = self.shown_frames();
        self.set_flag(&idx, flag);
        let after = self.shown_frames();
        let in_after = |i: usize| after.binary_search(&i).is_ok();
        if idx.is_empty() || idx.iter().any(|&i| in_after(i)) {
            return;
        }
        let last = idx
            .iter()
            .filter_map(|i| before.binary_search(i).ok())
            .max();
        let next = last.and_then(|k| {
            let later = before[k + 1..].iter().copied().find(|&b| in_after(b));
            later.or_else(|| before[..k].iter().rev().copied().find(|&b| in_after(b)))
        });
        self.selected.clear();
        self.active = next;
        if let Some(n) = next {
            self.selected.insert(n);
            self.anchor = Some(n);
            self.push_event(SessionEvent::ScrollGridTo { index: n });
        }
    }

    /// What the roll's frames share, from the crops they already have, for
    /// settling a detection made by hand on one of them.
    pub fn stored_roll_shapes(&self) -> crate::engine::frame::RollShapes {
        crate::engine::frame::roll_shapes(self.frames.iter().filter_map(|f| {
            let s = &f.sc.settings;
            let cropped = s.crop != [0.0; 4] || s.straighten != 0.0;
            let src = f.proxy().filter(|_| cropped)?;
            Some((
                crate::engine::frame::is_landscape(&src, s),
                crate::engine::frame::Detected {
                    crop: s.crop,
                    straighten: s.straighten,
                },
            ))
        }))
    }

    /// Crop and straighten each frame to its detected frame, free-form.
    pub fn detect_frames(&mut self, idx: &[usize]) {
        self.record(idx);
        let shapes = self.stored_roll_shapes();
        let mut missed = 0;
        for &i in idx {
            let f = &self.frames[i];
            let Some(src) = f.proxy() else {
                missed += 1;
                continue;
            };
            let mut settings = f.sc.settings.clone();
            settings.crop_aspect = CropAspect::Free;
            let found = crate::engine::frame::detect(&src, &settings, f.base_for(&src));
            let shared = shapes.of(crate::engine::frame::is_landscape(&src, &settings));
            match crate::engine::frame::settle(found, shared) {
                Some(d) => {
                    let s = &mut self.frames[i].sc.settings;
                    (s.crop, s.straighten) = (d.crop, d.straighten);
                    s.crop_aspect = CropAspect::Free;
                    self.mark_changed(i);
                }
                None => missed += 1,
            }
        }
        self.push_event(SessionEvent::InvalidateEditor);
        if missed > 0 {
            self.toast(format!("No frame edge found in {missed} frame(s)"), false);
        }
    }

    pub fn copy_settings(&mut self) {
        if let Some(i) = self.lead_selected() {
            self.clipboard = Some(self.frames[i].sc.settings.clone());
            let n = self.frames[i].name.clone();
            self.toast(format!("Copied settings from {n}"), false);
        }
    }

    pub fn paste_settings(&mut self) {
        self.paste_settings_to(self.sel_vec());
    }

    /// Paste the copied edit onto frames `idx`, as one undo step.
    pub fn paste_settings_to(&mut self, idx: Vec<usize>) {
        let Some(c) = self.clipboard.clone() else {
            return;
        };
        self.paste_edit_to(idx, &c);
    }

    /// Apply the edit `c` to frames `idx`, as one undo step.
    pub fn paste_edit_to(&mut self, idx: Vec<usize>, c: &Settings) {
        self.record(&idx);
        for &i in &idx {
            self.frames[i].sc.settings.copy_edit_from(c);
            if c.wb_mode != WbMode::Custom {
                self.frames[i].apply_wb_mode();
            }
            self.mark_changed(i);
            if self.editor_path.as_ref() == Some(&self.frames[i].path) {
                self.editor_committed = Some(self.frames[i].sc.settings.clone());
                self.push_event(SessionEvent::EditorCommitted {
                    path: self.frames[i].path.clone(),
                });
            }
        }
        self.push_event(SessionEvent::InvalidateEditor);
        let n = idx.len();
        self.toast(format!("Pasted settings to {n} frame(s)"), false);
    }

    /// Rotate frames a quarter turn, as one undo step (clockwise when `cw`).
    pub fn rotate_frames(&mut self, idx: &[usize], cw: bool) {
        if idx.is_empty() {
            return;
        }
        self.record(idx);
        for &i in idx {
            let s = &mut self.frames[i].sc.settings;
            s.rotation = (s.rotation + if cw { 1 } else { 3 }) % 4;
            s.crop = rotate_insets(s.crop, cw);
            self.mark_changed(i);
            if self.editor_path.as_ref() == Some(&self.frames[i].path) {
                self.editor_committed = Some(self.frames[i].sc.settings.clone());
                self.push_event(SessionEvent::EditorCommitted {
                    path: self.frames[i].path.clone(),
                });
            }
        }
        self.push_event(SessionEvent::InvalidateEditor);
    }
}

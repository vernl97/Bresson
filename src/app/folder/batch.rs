//! Batch edits on the selection: frame detection, copy/paste of settings,
//! paste to a set of frames and rotation.

use super::super::NlpApp;
use crate::engine::settings::*;

impl NlpApp {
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
        self.editor.invalidate();
        if missed > 0 {
            self.toast(format!("No frame edge found in {missed} frame(s)"), false);
        }
    }

    pub fn copy_settings(&mut self) {
        let lead = self
            .active
            .filter(|i| self.selected.contains(i))
            .or(self.selected.first().copied());
        if let Some(i) = lead {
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
            if self.editor.path.as_ref() == Some(&self.frames[i].path) {
                self.editor
                    .set_committed(self.frames[i].sc.settings.clone());
            }
        }
        self.editor.invalidate();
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
            s.crop = super::editor::rotate_insets(s.crop, cw);
            self.mark_changed(i);
            if self.editor.path.as_ref() == Some(&self.frames[i].path) {
                self.editor
                    .set_committed(self.frames[i].sc.settings.clone());
            }
        }
        self.editor.invalidate();
    }
}

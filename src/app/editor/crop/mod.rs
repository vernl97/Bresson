//! Crop & straighten, laid out like Lightroom's: a panel under the tool strip (Aspect
//! and its lock, turns, level, Auto, Angle, Reset, Close), a bar under the canvas (Tool
//! Overlay, Done), and the pending crop's overlay on the canvas.

use eframe::egui;

use super::Tool;
use crate::app::NlpApp;
use crate::engine::settings::*;

mod overlay;
mod panel;

pub(in crate::app) use crate::session::tools::crop::{
    CropEdit, CropGrid, Handle, Level, frame_aspect, lock_aspect,
};

/// What the Aspect row leaves beside its dropdown: the lock button and the gap to it.
/// Less than they take and the sidebar grows on every frame.
const LOCK_W: f32 = 40.0;

impl NlpApp {
    pub(crate) fn enter_crop(&mut self, i: usize) {
        let c = CropEdit::from_settings(
            &self.session.frames[i].sc.settings,
            self.editor.src().map(|s| s.as_ref()),
        );
        self.editor.set_tool(Tool::Crop(c));
        self.editor.zoom = None;
        self.editor.pan = egui::Vec2::ZERO;
        self.editor.preview.engine.dirty = true;
    }

    pub(super) fn apply_crop(&mut self, i: usize) {
        if let Some(c) = self.editor.crop().copied() {
            self.editor.close_tool();
            let mut s = self.session.frames[i].sc.settings.clone();
            c.apply_to(&mut s);
            self.dispatch(crate::session::Action::CommitEdit {
                index: i,
                settings: s,
            });
        }
        self.editor.preview.engine.dirty = true;
    }

    /// Aspect (w / h) of the frame after its quarter turns, which the crop
    /// insets are relative to.
    fn frame_aspect(&self) -> Option<f32> {
        let rotation = match self.editor.crop() {
            Some(c) => c.rotation,
            None => self
                .session
                .active
                .and_then(|i| self.session.frames.get(i))
                .map_or(0, |f| f.sc.settings.rotation),
        };
        let src = self.editor.src()?;
        Some(frame_aspect(src, rotation))
    }

    /// Shrink the pending crop to the selected aspect ratio.
    fn fit_pending_crop(&mut self) {
        let Some(frame) = self.frame_aspect() else {
            return;
        };
        if let Some(c) = self.editor.crop_mut() {
            c.fit_aspect(frame);
        }
    }

    /// Quarter turn or mirror inside Crop & straighten. It is pending like the
    /// crop, so the insets turn with the picture and Cancel puts both back.
    pub(super) fn crop_transform(&mut self, turn: Option<bool>) {
        if let Some(mut c) = self.editor.crop().copied() {
            c.transform(turn, self.editor.src().map(|s| s.as_ref()));
            self.editor.put_back(Tool::Crop(c), true);
        }
        self.editor.preview.engine.dirty = true;
    }

    /// Propose the detected frame as the pending crop. The frame is found
    /// free-form and the aspect lock released, so the crop follows the frame.
    pub(super) fn detect_frame(&mut self, i: usize) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        match crate::session::tools::crop::detect_crop(
            &src,
            &self.session.frames[i],
            self.editor.crop(),
            &self.session.stored_roll_shapes(),
        ) {
            Some(d) => {
                if let Some(c) = self.editor.crop_mut() {
                    c.apply_detected(d.crop, d.straighten);
                    self.editor.preview.engine.dirty = true;
                }
            }
            None => self.session.toast("No frame edge found", false),
        }
    }

    pub(super) fn cancel_crop(&mut self) {
        if self.editor.crop().is_some() {
            self.editor.close_tool();
        }
        self.editor.preview.engine.dirty = true;
    }
}

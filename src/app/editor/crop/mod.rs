//! Crop & straighten, laid out like Lightroom's: a panel under the tool strip (Aspect
//! and its lock, turns, level, Auto, Angle, Reset, Close), a bar under the canvas (Tool
//! Overlay, Done), and the pending crop's overlay on the canvas.

use eframe::egui;

use super::Tool;
use crate::app::NlpApp;
use crate::engine::settings::*;

mod overlay;
mod panel;
#[cfg(test)]
mod tests;

/// Which part of the crop rectangle is being dragged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Handle {
    Move,
    L,
    R,
    T,
    B,
    TL,
    TR,
    BL,
    BR,
}

/// What the Aspect row leaves beside its dropdown: the lock button and the gap to it.
/// Less than they take and the sidebar grows on every frame.
const LOCK_W: f32 = 40.0;

/// When the crop's rule-of-thirds grid shows (the bar's Tool Overlay).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::app) enum CropGrid {
    #[default]
    Always,
    /// While the crop or the angle is being changed.
    Auto,
    Never,
}

impl CropGrid {
    const ALL: [Self; 3] = [Self::Always, Self::Auto, Self::Never];

    fn label(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::Auto => "Auto",
            Self::Never => "Never",
        }
    }
}

/// The level tool: off, armed for the next drag, or drawing its line.
#[derive(Clone, Copy, Default, PartialEq)]
pub(in crate::app) enum Level {
    #[default]
    Off,
    Armed,
    Drawing([egui::Pos2; 2]),
}

impl Level {
    pub(in crate::app) fn on(self) -> bool {
        self != Self::Off
    }
}

/// Uncommitted crop / straighten state while crop mode is open.
#[derive(Clone, Copy)]
pub(in crate::app) struct CropEdit {
    pub(super) insets: [f32; 4],
    pub(super) angle: f32,
    aspect: CropAspect,
    /// The shape the lock goes back to.
    locked_aspect: CropAspect,
    /// A fixed ratio turned the other way (portrait on a landscape frame).
    swapped: bool,
    /// Quarter turns and mirror, pending like the crop: Cancel undoes them.
    pub(super) rotation: u8,
    pub(super) flip_h: bool,
    drag: Option<Handle>,
    /// The next drag draws a line that should be horizontal or vertical.
    pub(super) level: Level,
    /// The Angle slider is being dragged, which counts as changing the crop for the grid.
    straightening: bool,
}

impl CropEdit {
    /// Width : height the crop keeps for a frame of aspect `frame`, if any.
    fn ratio(&self, frame: f32) -> Option<f32> {
        self.aspect
            .ratio(frame)
            .map(|r| if self.swapped { 1.0 / r } else { r })
    }
}

/// Make the insets keep `k` (width : height in percent units) while `h` is
/// dragged; the opposite edge or corner stays put.
pub(super) fn lock_aspect(ins: &mut [f32; 4], h: Handle, k: f32) {
    let [l, t, r, b] = *ins;
    let (w, hh) = (100.0 - l - r, 100.0 - t - b);
    match h {
        Handle::TL | Handle::TR | Handle::BL | Handle::BR => {
            let left = matches!(h, Handle::TL | Handle::BL);
            let top = matches!(h, Handle::TL | Handle::TR);
            let max_w = 100.0 - if left { r } else { l };
            let max_h = 100.0 - if top { b } else { t };
            let nw = w.max(hh * k).min(max_w.min(max_h * k)).max(1.0);
            let nh = nw / k;
            if left {
                ins[0] = 100.0 - r - nw;
            } else {
                ins[2] = 100.0 - l - nw;
            }
            if top {
                ins[1] = 100.0 - b - nh;
            } else {
                ins[3] = 100.0 - t - nh;
            }
        }
        Handle::L | Handle::R => {
            let cy = t + hh / 2.0;
            let max_w = 100.0 - if h == Handle::L { r } else { l };
            let nw = w.min(max_w).min(2.0 * cy.min(100.0 - cy) * k).max(1.0);
            let nh = nw / k;
            if h == Handle::L {
                ins[0] = 100.0 - r - nw;
            } else {
                ins[2] = 100.0 - l - nw;
            }
            ins[1] = cy - nh / 2.0;
            ins[3] = 100.0 - cy - nh / 2.0;
        }
        Handle::T | Handle::B => {
            let cx = l + w / 2.0;
            let max_h = 100.0 - if h == Handle::T { b } else { t };
            let nh = hh.min(max_h).min(2.0 * cx.min(100.0 - cx) / k).max(1.0);
            let nw = nh * k;
            if h == Handle::T {
                ins[1] = 100.0 - b - nh;
            } else {
                ins[3] = 100.0 - t - nh;
            }
            ins[0] = cx - nw / 2.0;
            ins[2] = 100.0 - cx - nw / 2.0;
        }
        Handle::Move => {}
    }
}

/// Rotate crop insets [l, t, r, b] with the image.
pub(crate) fn rotate_insets(c: [f32; 4], clockwise: bool) -> [f32; 4] {
    if clockwise {
        [c[3], c[0], c[1], c[2]]
    } else {
        [c[1], c[2], c[3], c[0]]
    }
}

impl NlpApp {
    pub(crate) fn enter_crop(&mut self, i: usize) {
        let s = &self.frames[i].sc.settings;
        let mut c = CropEdit {
            insets: s.crop,
            angle: s.straighten,
            aspect: s.crop_aspect,
            locked_aspect: if s.crop_aspect == CropAspect::Free {
                CropAspect::Original
            } else {
                s.crop_aspect
            },
            swapped: false,
            rotation: s.rotation,
            flip_h: s.flip_h,
            drag: None,
            level: Level::Off,
            straightening: false,
        };
        // A fixed ratio saved the other way round reopens that way round.
        if let Some(frame) = self.frame_aspect_for(c.rotation)
            && let Some(r) = c.aspect.ratio(frame)
        {
            let [l, t, rr, b] = c.insets;
            let shape = (100.0 - l - rr) * frame / (100.0 - t - b).max(0.01);
            c.swapped = (shape >= 1.0) != (r >= 1.0) && (r - 1.0).abs() > 1e-3;
        }
        self.editor.set_tool(Tool::Crop(c));
        self.fit_pending_crop();
        self.editor.zoom = None;
        self.editor.pan = egui::Vec2::ZERO;
        self.editor.preview.dirty = true;
    }

    pub(super) fn apply_crop(&mut self, i: usize) {
        if let Some(c) = self.editor.crop().copied() {
            self.editor.close_tool();
            let before = self.frames[i].sc.settings.clone();
            let mut s = before.clone();
            s.crop = c.insets;
            s.straighten = c.angle;
            s.crop_aspect = c.aspect;
            s.rotation = c.rotation;
            s.flip_h = c.flip_h;
            self.apply_change(i, &before, s);
        }
        self.editor.preview.dirty = true;
    }

    /// Aspect (w / h) of the frame after its quarter turns, which the crop
    /// insets are relative to.
    fn frame_aspect(&self) -> Option<f32> {
        let rotation = match self.editor.crop() {
            Some(c) => c.rotation,
            None => self
                .active
                .and_then(|i| self.frames.get(i))
                .map_or(0, |f| f.sc.settings.rotation),
        };
        self.frame_aspect_for(rotation)
    }

    fn frame_aspect_for(&self, rotation: u8) -> Option<f32> {
        let src = self.editor.src()?;
        let (w, h) = (src.width as f32, src.height as f32);
        Some(if rotation % 2 == 1 { h / w } else { w / h })
    }

    /// Shrink the pending crop to the selected aspect ratio.
    fn fit_pending_crop(&mut self) {
        let Some(frame) = self.frame_aspect() else {
            return;
        };
        if let Some(c) = self.editor.crop_mut()
            && let Some(ratio) = c.ratio(frame)
        {
            c.insets = crate::engine::frame::fit_aspect(c.insets, frame, ratio);
        }
    }

    /// Quarter turn or mirror inside Crop & straighten. It is pending like the
    /// crop, so the insets turn with the picture and Cancel puts both back.
    pub(super) fn crop_transform(&mut self, turn: Option<bool>) {
        if let Some(c) = self.editor.crop_mut() {
            match turn {
                Some(cw) => {
                    c.rotation = (c.rotation + if cw { 1 } else { 3 }) % 4;
                    c.insets = rotate_insets(c.insets, cw);
                }
                None => {
                    c.flip_h = !c.flip_h;
                    c.insets = [c.insets[2], c.insets[1], c.insets[0], c.insets[3]];
                }
            }
        }
        self.fit_pending_crop();
        self.editor.preview.dirty = true;
    }

    /// Propose the detected frame as the pending crop. The frame is found
    /// free-form and the aspect lock released, so the crop follows the frame.
    pub(super) fn detect_frame(&mut self, i: usize) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        let f = &self.frames[i];
        let mut settings = f.sc.settings.clone();
        settings.crop_aspect = CropAspect::Free;
        if let Some(c) = self.editor.crop() {
            settings.rotation = c.rotation;
            settings.flip_h = c.flip_h;
        }
        let found = crate::engine::frame::detect(&src, &settings, f.base_for(&src));
        let shared = self
            .stored_roll_shapes()
            .of(crate::engine::frame::is_landscape(&src, &settings));
        match crate::engine::frame::settle(found, shared) {
            Some(d) => {
                if let Some(c) = self.editor.crop_mut() {
                    (c.insets, c.angle) = (d.crop, d.straighten);
                    c.aspect = CropAspect::Free;
                    c.swapped = false;
                    self.editor.preview.dirty = true;
                }
            }
            None => self.toast("No frame edge found", false),
        }
    }

    pub(super) fn cancel_crop(&mut self) {
        if self.editor.crop().is_some() {
            self.editor.close_tool();
        }
        self.editor.preview.dirty = true;
    }
}

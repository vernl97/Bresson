//! The canvas's right-click menu and the eyedropper's sampling.

use eframe::egui;

use super::super::Pick;
use super::ZoomReq;
use super::sample;
use crate::app::NlpApp;
use crate::app::widgets;
use crate::engine::decode;
use crate::engine::pipeline;
use crate::engine::settings::{FilmBase, WbMode};
use crate::session::Action;

impl NlpApp {
    /// Right-click menu on the preview.
    pub(super) fn canvas_menu(&mut self, ui: &mut egui::Ui, i: usize) {
        let converted = self.session.frames[i].sc.is_converted();
        if ui
            .button("Auto")
            .on_hover_text("Detect the frame and open it in Crop & straighten")
            .clicked()
        {
            self.enter_crop(i);
            self.detect_frame(i);
            ui.close();
        }
        if ui.button("Crop & straighten…").clicked() {
            self.enter_crop(i);
            ui.close();
        }
        ui.separator();
        if ui.button("Rotate left").clicked() {
            self.dispatch(Action::RotateFrame {
                index: i,
                clockwise: false,
            });
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
        if ui.button("Rotate right").clicked() {
            self.dispatch(Action::RotateFrame {
                index: i,
                clockwise: true,
            });
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
        if ui.button("Flip horizontally").clicked() {
            self.dispatch(Action::FlipFrameHorizontal { index: i });
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
        ui.separator();
        if ui.button("Pick white balance").clicked() {
            self.set_pick(Some(Pick::WhiteBalance));
            ui.close();
        }
        if ui.button("Pick film base").clicked() {
            self.set_pick(Some(Pick::FilmBase));
            ui.close();
        }
        ui.separator();
        if widgets::checkbox(ui, &mut self.editor.before.clone(), "Before / after").clicked() {
            self.editor.before = !self.editor.before;
            self.editor.split = false;
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
        if widgets::checkbox(ui, &mut self.editor.split.clone(), "Split view").clicked() {
            self.editor.split = !self.editor.split;
            self.editor.before = false;
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
        if converted
            && widgets::checkbox(ui, &mut self.editor.clip_view.clone(), "Show clipping").clicked()
        {
            self.editor.clip_view = !self.editor.clip_view;
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
        if ui
            .button(if self.editor.zoom.is_some() {
                "Zoom to fit"
            } else {
                "Zoom in"
            })
            .clicked()
        {
            self.editor.zoom_req = Some(if self.editor.zoom.is_some() {
                ZoomReq::Absolute(0.0)
            } else {
                ZoomReq::Factor(2.0)
            });
            ui.close();
        }
        ui.separator();
        if ui.button("Reset edits").clicked() {
            let mut s = self.session.frames[i].sc.settings.clone();
            self.session.reset_edits(i, &mut s);
            self.dispatch(Action::CommitEdit {
                index: i,
                settings: s,
            });
            self.editor.preview.engine.dirty = true;
            ui.close();
        }
    }

    pub(super) fn do_pick(&mut self, i: usize, pick: Pick, u: f32, v: f32) {
        let before = self.session.frames[i].sc.settings.clone();
        let mut s = before.clone();
        match pick {
            Pick::WhiteBalance => {
                let Some(neg) = &self.editor.preview.engine.neg else {
                    return;
                };
                let f = &self.session.frames[i];
                let Some(levels) =
                    pipeline::levels_for(&s, f.sc.analysis.as_ref(), f.sc.roll.as_ref())
                else {
                    self.session
                        .toast("Convert the negative first, then pick a neutral.", true);
                    return;
                };
                let avg = sample(&neg.data, neg.width, neg.height, u, v, 3).map(|d| d as f64);
                match crate::engine::curve::eyedropper_wb(avg, &levels, &s) {
                    Ok((t, n)) => {
                        s.wb_temp = (t * 100.0).round() / 100.0;
                        s.wb_tint = (n * 100.0).round() / 100.0;
                        s.wb_mode = WbMode::Custom;
                    }
                    Err(msg) => {
                        self.session.toast(msg, true);
                        return;
                    }
                }
            }
            Pick::FilmBase => {
                let Some(src) = self.editor.src() else { return };
                let (d, w, h) = decode::geometry(
                    &src.data,
                    src.width,
                    src.height,
                    s.rotation,
                    s.flip_h,
                    s.straighten,
                    s.crop,
                );
                s.film_base_sample = sample(&d, w, h, u, v, 4);
                s.film_base = FilmBase::Sampled;
            }
        }
        if self.session.apply_editor_change(i, &before, s) {
            self.editor.preview.engine.dirty = true;
        }
    }
}

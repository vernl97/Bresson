//! The Editor View layout: toolbar, canvas and sidebar, plus the small
//! helpers that frame them.

use eframe::egui;

use super::super::NlpApp;
use super::super::widgets::theme;
use super::*;

impl NlpApp {
    pub(crate) fn editor_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(i) = self.editor_index() else {
            self.view = View::Folder;
            return;
        };
        let pointer_down = ctx.input(|inp| inp.pointer.any_down());
        if self.editor_shortcuts(&ctx, i) {
            return;
        }
        self.track_history(i, pointer_down);
        self.update_preview(&ctx, i, pointer_down);
        if self.editor.preview.dirty {
            ctx.request_repaint();
        }

        let before = self.frames[i].sc.settings.clone();
        let mut s = before.clone();

        egui::Panel::top("editor_toolbar")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| self.toolbar(ui, i, &mut s));

        // The toolbar may have left the editor (back) or switched frames.
        if self.view != View::Editor || self.editor_index() != Some(i) {
            return;
        }
        // Laid out before the sidebar so it spans the full window width and the
        // sidebar sits on top of it instead of running down beside it.
        if self.editor.filmstrip && self.frames.len() > 1 {
            // Resizable from its top edge; egui keeps the chosen height for this panel id.
            egui::Panel::bottom("editor_filmstrip")
                .resizable(true)
                .default_size(FILMSTRIP_H)
                .size_range(FILMSTRIP_H_RANGE)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG)
                        .inner_margin(egui::Margin::symmetric(0, 2)),
                )
                .show(ui, |ui| self.filmstrip(ui, i));
            if self.editor_index() != Some(i) {
                return;
            }
        }

        // Also before the sidebar, so the bar runs as far as the filmstrip. Crop &
        // straighten swaps the bar's contents, never its place, so the picture stays put.
        egui::Panel::bottom("editor_view_bar")
            .exact_size(VIEW_BAR_H)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| {
                if self.editor.crop().is_some() {
                    self.crop_bar(ui, i);
                } else if self.editor.heal().is_some() {
                    self.heal_bar(ui);
                } else if self.editor.burn().is_some() {
                    self.burn_bar(ui);
                } else {
                    self.view_bar(ui, i);
                }
            });
        // The view bar may have moved to another frame.
        if self.view != View::Editor || self.editor_index() != Some(i) {
            return;
        }

        egui::Panel::right("editor_sidebar")
            .resizable(true)
            .default_size(340.0)
            .min_size(300.0)
            .max_size(480.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 6,
                        top: 0,
                        bottom: 8,
                    }),
            )
            .show(ui, |ui| self.sidebar(ui, i, &mut s));

        if self.editor_index() == Some(i) && self.editor.crop().is_none() {
            self.apply_change(i, &before, s);
        } else if self.editor_index() == Some(i) {
            // In crop mode only geometry-independent edits apply directly.
            let mut s2 = s;
            s2.crop = before.crop;
            s2.straighten = before.straighten;
            self.apply_change(i, &before, s2);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::CANVAS))
            .show(ui, |ui| {
                self.canvas(ui, i);
                self.info_overlay(ui, i);
            });
    }

    /// Display scale of 100 % relative to the preview's own size.
    pub(crate) fn full_scale(&self) -> f32 {
        self.editor
            .src()
            .map(|s| {
                s.info.full_width.max(s.info.full_height) as f32 / s.width.max(s.height) as f32
            })
            .unwrap_or(1.0)
    }

    /// Recompute Temp / Tint for `s`'s WB mode on this frame: stored values
    /// only carry over for Custom WB, as when the plugin applies saved settings.
    pub(crate) fn refresh_wb(&self, i: usize, s: &mut Settings) {
        if s.wb_mode == WbMode::Custom {
            return;
        }
        (s.wb_temp, s.wb_tint) = self.frames[i].wb_values(s).unwrap_or((0.0, 0.0));
    }

    /// `resetSettings`: back to the positive, B+W or colour defaults,
    /// keeping the frame's source fields and engine preset.
    pub(crate) fn reset_edits(&self, i: usize, s: &mut Settings) {
        let keep = s.clone();
        *s = Settings::default();
        s.keep_frame_fields(&keep);
        if s.image_type == ImageType::Positive {
            s.apply_positive_defaults();
        } else if s.is_monochrome() {
            s.apply_mono_defaults();
        }
        self.refresh_wb(i, s);
    }
}

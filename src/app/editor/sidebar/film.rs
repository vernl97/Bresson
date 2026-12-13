//! The film dialog: film stock, camera and exposure metadata.

use eframe::egui::{self, RichText};

use crate::app::NlpApp;
use crate::app::widgets::{self, theme};
use crate::engine::settings::*;
use crate::session::Action;

impl NlpApp {
    /// The ⋯ menu's "Film & roll…" dialog: film details and roll controls.
    pub(crate) fn film_dialog(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        if !self.editor.film_open {
            return;
        }
        let r = widgets::modal(ui.ctx(), "film_modal", 320.0, |ui| {
            ui.label(
                RichText::new("Film & roll")
                    .font(theme::medium(16.0))
                    .color(theme::TEXT),
            );
            ui.add_space(12.0);
            self.film_details(ui, i);
            self.roll_controls(ui, i, s);
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(widgets::primary("Done")).clicked()
            })
            .inner
        });
        if r.inner || r.should_close() {
            self.editor.film_open = false;
        }
    }

    /// Film and capture details: written to the exported EXIF and used by
    /// the export file name tokens.
    pub(crate) fn film_details(&mut self, ui: &mut egui::Ui, i: usize) {
        let changed = crate::app::roll::film_fields(
            ui,
            "film_meta",
            &mut self.session.frames[i].sc.metadata,
            true,
        );
        if changed {
            self.dispatch(Action::FrameMetadataChanged { index: i });
        }
        // Copy to the frame's roll, or to the whole folder.
        let roll = self.session.frames[i]
            .sc
            .roll
            .as_ref()
            .map(|r| r.id.clone());
        let others: Vec<usize> = (0..self.session.frames.len())
            .filter(|&k| k != i)
            .filter(|&k| {
                roll.is_none()
                    || self.session.frames[k].sc.roll.as_ref().map(|r| &r.id) == roll.as_ref()
            })
            .collect();
        if !others.is_empty() {
            ui.add_space(6.0);
            let scope = if roll.is_some() { "roll" } else { "folder" };
            let label = format!("Apply to {scope} ({} frames)", others.len());
            if ui
                .add(widgets::ghost(&label).min_size(egui::vec2(ui.available_width(), 28.0)))
                .on_hover_text(format!(
                    "Copy these details to {} other frame(s)",
                    others.len()
                ))
                .clicked()
            {
                self.dispatch(Action::ApplyMetadataToRoll { index: i });
            }
        }
        ui.add_space(8.0);
    }
}

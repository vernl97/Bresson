//! The Projects screen: the list of opened rolls, its cards, and removing or
//! locating a roll's folder.

use std::path::PathBuf;

use eframe::egui;

use super::super::picker;
use super::cover::{
    cards::{RowAction, roll_card},
    grid_layout,
};
use super::*;
use crate::session::Action;

impl NlpApp {
    /// Every roll opened before, most recent first.
    pub(crate) fn projects_ui(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<(PathBuf, RowAction)> = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                let w = ui.available_width().min(LIST_MAX_W);
                ui.vertical_centered(|ui| {
                    ui.set_max_width(w);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Rolls")
                                .font(theme::medium(20.0))
                                .color(theme::TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(widgets::primary("Open…"))
                                .on_hover_text("Open a folder or scans (or drop them here)")
                                .clicked()
                            {
                                self.choose_anything();
                            }
                            if ui
                                .add(widgets::ghost("New roll…"))
                                .on_hover_text("Choose or create a folder, then scan film into it")
                                .clicked()
                            {
                                self.choose_new_roll();
                            }
                        });
                    });
                    ui.add_space(14.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let (cols, card) = grid_layout(ui.available_width());
                        let dirs = self.session.defaults.projects.clone();
                        for row in dirs.chunks(cols) {
                            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), card.y));
                            for (i, dir) in row.iter().enumerate() {
                                let x = i as f32 * (card.x + CARD_GAP);
                                let r = egui::Rect::from_min_size(rect.min + vec2(x, 0.0), card);
                                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                                let summary = self.session.roll.summaries.get(dir);
                                let frames = self.textures.roll_cover(dir).unwrap_or(&[]);
                                let (a, visible) = roll_card(&mut child, r, dir, summary, frames);
                                if visible && !self.session.roll.summaries.contains_key(dir) {
                                    self.dispatch(Action::RequestRollCover { dir: dir.clone() });
                                }
                                if let Some(a) = a {
                                    action = Some((dir.clone(), a));
                                }
                            }
                            ui.add_space(CARD_GAP);
                        }
                        // Open's tooltip and the drop overlay teach this once there are rolls.
                        if dirs.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Drop a roll folder or scans anywhere to open them")
                                    .small()
                                    .color(theme::FAINT),
                            );
                        }
                    });
                });
            });
        widgets::drop_overlay(ui.ctx());
        let Some((dir, action)) = action else {
            return;
        };
        match action {
            RowAction::Open => {
                self.session.roll.projects_open = false;
                self.dispatch(Action::OpenFolder { dir });
            }
            // Opened, so that the stock also reaches the frames (`save_roll_info`).
            RowAction::Details => {
                self.session.roll.projects_open = false;
                self.dispatch(Action::OpenFolder { dir: dir.clone() });
                self.session.roll.banner = None;
                self.dispatch(Action::OpenRollDialog { dir, new: false });
            }
            RowAction::Remove => {
                self.dispatch(Action::RemoveProject { dir });
            }
            RowAction::Locate => {
                let start = dir.ancestors().skip(1).find(|p| p.is_dir());
                if let Some(new) = picker::pick_folder(start, Some(picker::LOCATE_PROMPT)) {
                    self.dispatch(Action::RelocateProject { old: dir, new });
                }
            }
        }
    }
}

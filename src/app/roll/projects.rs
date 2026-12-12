//! The Projects screen: the list of opened rolls, its cards, and removing or
//! locating a roll's folder.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::*;

impl NlpApp {
    pub(crate) fn show_projects(&mut self) {
        self.roll.covers.clear();
        self.roll.projects_open = true;
    }

    /// Choose or create a folder and open it as a roll: its empty grid is
    /// where the Scan button lives.
    pub(crate) fn choose_new_roll(&mut self) {
        let start = self
            .defaults
            .last_folder
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        if let Some(dir) = picker::pick_folder(start.as_deref(), Some(picker::NEW_ROLL_PROMPT)) {
            self.open_folder(&dir);
        }
    }

    /// Load a row's details and strip off the UI thread: the folder may be on
    /// a slow or unplugged drive.
    pub(crate) fn request_cover(&mut self, dir: &Path) {
        self.roll
            .covers
            .insert(dir.to_path_buf(), RollCover::default());
        let dir = dir.to_path_buf();
        let tx = self.jobs.sender();
        let ctx = self.jobs.ctx().clone();
        self.jobs.spawn(move || {
            let exists = dir.is_dir();
            let scans = if exists {
                jobs::folder_scans(&dir)
            } else {
                Vec::new()
            };
            let sidecars: Vec<_> = scans.iter().map(|p| sidecar::load(p)).collect();
            let edited = scans
                .iter()
                .filter_map(|p| {
                    std::fs::metadata(sidecar::sidecar_path(p))
                        .ok()?
                        .modified()
                        .ok()
                })
                .max()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            let _ = tx.send(JobResult::RollSummary {
                dir: dir.clone(),
                exists,
                info: sidecar::load_roll_info(&dir),
                count: scans.len(),
                edited,
            });
            ctx.request_repaint();
            let candidates: Vec<(Flag, bool)> = scans
                .iter()
                .zip(&sidecars)
                .map(|(p, sc)| match sc {
                    Some(sc) => (
                        sc.flag,
                        sc.is_converted() && sidecar::thumb_path(p).is_some_and(|t| t.exists()),
                    ),
                    None => (Flag::None, false),
                })
                .collect();
            let mut picked = pick_cover(&candidates, COVER_FRAMES);
            pick_leads(&mut picked, &candidates);
            let frames = picked
                .into_iter()
                .enumerate()
                .filter_map(|(k, i)| render_cover_frame(&scans[i], sidecars[i].as_ref()?, k == 0))
                .collect();
            JobResult::RollCover { dir, frames }
        });
    }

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
                        let dirs = self.defaults.projects.clone();
                        for row in dirs.chunks(cols) {
                            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), card.y));
                            for (i, dir) in row.iter().enumerate() {
                                let x = i as f32 * (card.x + CARD_GAP);
                                let r = egui::Rect::from_min_size(rect.min + vec2(x, 0.0), card);
                                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                                let (a, visible) =
                                    roll_card(&mut child, r, dir, self.roll.covers.get(dir));
                                if visible && !self.roll.covers.contains_key(dir) {
                                    self.request_cover(dir);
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
                self.roll.projects_open = false;
                self.open_folder(&dir);
            }
            // Opened, so that the stock also reaches the frames (`save_roll_info`).
            RowAction::Details => {
                self.roll.projects_open = false;
                self.open_folder(&dir);
                self.roll.banner = None;
                self.open_roll_dialog(&dir, false);
            }
            RowAction::Remove => {
                let name = self
                    .roll
                    .covers
                    .get(&dir)
                    .and_then(|c| c.info.as_ref())
                    .map_or_else(|| folder_name(&dir), |i| roll_name(&dir, Some(i)));
                sidecar::forget_project(&mut self.defaults, &dir);
                self.roll.covers.remove(&dir);
                let _ = sidecar::save_defaults(&self.defaults);
                self.toast(format!("Removed {name} from the list"), false);
            }
            RowAction::Locate => {
                let start = dir.ancestors().skip(1).find(|p| p.is_dir());
                if let Some(new) = picker::pick_folder(start, Some(picker::LOCATE_PROMPT)) {
                    sidecar::relocate_project(&mut self.defaults, &dir, &new);
                    self.roll.covers.remove(&dir);
                    self.roll.covers.remove(&new);
                    let _ = sidecar::save_defaults(&self.defaults);
                }
            }
        }
    }
}

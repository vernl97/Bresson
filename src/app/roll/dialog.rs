//! The roll dialog and its banner: naming a roll, its film stock and
//! metadata, and saving `NLP/roll.json`.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};

use super::*;

impl NlpApp {
    /// Open the roll info dialog for `dir`, pre-filled from its `roll.json`.
    pub(crate) fn open_roll_dialog(&mut self, dir: &Path, new: bool) {
        let info = self.roll.info.clone().unwrap_or_else(|| RollInfo {
            name: folder_name(dir),
            ..Default::default()
        });
        let source = self
            .main_source()
            .filter(|_| self.folder.as_deref() == Some(dir));
        self.roll.dialog = Some(RollDialog {
            dir: dir.to_path_buf(),
            info,
            new,
            source,
        });
    }

    /// Show the "New roll" banner for a folder opened for the first time.
    pub(crate) fn offer_new_roll(&mut self, dir: &Path) {
        self.roll.banner = Some(RollDialog {
            dir: dir.to_path_buf(),
            info: RollInfo {
                name: folder_name(dir),
                ..Default::default()
            },
            new: true,
            source: None,
        });
    }

    /// The "New roll" banner: the film stock inline, the rest in the
    /// roll dialog. Dismissing it keeps the folder name as the roll name.
    pub(crate) fn roll_banner_ui(&mut self, ui: &mut egui::Ui) {
        let Some(mut d) = self.roll.banner.take() else {
            return;
        };
        let (mut save, mut more, mut dismiss) = (false, false, false);
        egui::Panel::top("roll_banner")
            .exact_size(38.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // The roll's name is already in the top bar (and in More
                    // details); the banner only asks what film it is.
                    ui.label(RichText::new("Film on this roll").color(theme::MUTED));
                    ui.add_space(4.0);
                    let enter = |r: &egui::Response| {
                        r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter))
                    };
                    let r = widgets::stock_combo(
                        ui,
                        &mut d.info.metadata.film_stock,
                        "e.g. Portra 400",
                        220.0,
                    );
                    save |= enter(&r);
                    // Saving is the main action only once there is a stock to save.
                    let has_stock = !d.info.metadata.film_stock.trim().is_empty();
                    save |= ui
                        .add_enabled(
                            has_stock,
                            if has_stock {
                                widgets::primary("Save")
                            } else {
                                widgets::ghost("Save")
                            },
                        )
                        .clicked();
                    more = ui
                        .add(
                            egui::Button::new(
                                RichText::new("More details…").small().color(theme::MUTED),
                            )
                            .frame(false),
                        )
                        .clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        dismiss =
                            widgets::icon_button(ui, widgets::Icon::Close, "Dismiss", false, true)
                                .clicked();
                    });
                });
            });
        if save || dismiss {
            let RollDialog { dir, info, .. } = d;
            self.save_roll_info(&dir, info);
        } else if more {
            self.roll.dialog = Some(d);
        } else {
            self.roll.banner = Some(d);
        }
    }

    /// The open roll's custom export folder.
    pub(crate) fn roll_export_dir(&self) -> Option<PathBuf> {
        self.roll.info.as_ref().and_then(|r| r.export_dir.clone())
    }

    /// Remember a custom export folder (`None`: next to the scans), with
    /// the roll when a folder is open, else as the app default.
    pub(crate) fn set_export_dir(&mut self, dir: Option<PathBuf>) {
        match self.folder.clone().filter(|_| !self.single_mode) {
            Some(f) => {
                let mut info = self.roll.info.clone().unwrap_or_else(|| RollInfo {
                    name: folder_name(&f),
                    ..Default::default()
                });
                info.export_dir = dir;
                self.save_roll_info(&f, info);
                self.defaults.export.output_dir = None;
            }
            None => self.defaults.export.output_dir = dir,
        }
        let _ = sidecar::save_defaults(&self.defaults);
    }

    /// Write the roll info and give it to frames without film details of their own.
    pub(crate) fn save_roll_info(&mut self, dir: &Path, mut info: RollInfo) {
        if info.created == 0 {
            info.created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
        }
        if let Err(e) = sidecar::save_roll_info(dir, &info) {
            self.toast(format!("Could not save roll info: {e}"), true);
            return;
        }
        let old = self
            .roll
            .info
            .as_ref()
            .map(|r| r.metadata.clone())
            .unwrap_or_default();
        // A stock from the list also selects that film's crosstalk matrix.
        let crosstalk = (info.metadata.film_stock != old.film_stock)
            .then(|| crate::engine::presets::crosstalk_id_for_stock(&info.metadata.film_stock))
            .flatten();
        for f in &mut self.frames {
            if f.sc.metadata == FilmMetadata::default() || f.sc.metadata == old {
                f.sc.metadata = info.metadata.clone();
                f.dirty_since = Some(self.time);
                if let Some(id) = crosstalk {
                    f.sc.settings.crosstalk = id.to_string();
                    f.thumb_dirty = true;
                }
            }
        }
        if crosstalk.is_some() {
            // The frame open in the editor re-prepares with the new matrix.
            self.editor.invalidate();
        }
        self.roll.covers.remove(dir);
        self.roll.info = Some(info);
    }

    pub(crate) fn roll_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.roll.dialog.take() else {
            return;
        };
        let mut save = false;
        let mut close = false;
        let r = widgets::modal(ctx, "roll_modal", 420.0, |ui| {
            ui.label(
                RichText::new(if d.new { "New roll" } else { "Roll info" })
                    .font(theme::medium(16.0))
                    .color(theme::TEXT),
            );
            ui.label(
                RichText::new("Applies to every frame in this folder")
                    .small()
                    .color(theme::MUTED),
            );
            ui.add_space(14.0);
            widgets::form_with(ui, FILM_LABEL_W, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                widgets::form_text(ui, "Name", &mut d.info.name, "");
                widgets::form_text(ui, "Date", &mut d.info.date, "e.g. 2026-10-01");
            });
            ui.add_space(4.0);
            film_fields(ui, "roll_film", &mut d.info.metadata, false);
            if let Some(source) = d.source.as_mut() {
                ui.add_space(4.0);
                widgets::form_with(ui, FILM_LABEL_W, |ui| {
                    widgets::fl_combo(
                        ui,
                        "Scan source",
                        source,
                        Source::ALL,
                        Source::label,
                        "Detected from the files. Changing it converts the whole roll again.",
                    );
                });
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Notes").small().color(theme::MUTED));
            ui.add(
                egui::TextEdit::multiline(&mut d.info.notes)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(widgets::primary("Save")).clicked() {
                    save = true;
                }
                if ui
                    .add(widgets::ghost(if d.new { "Skip" } else { "Cancel" }))
                    .clicked()
                {
                    close = true;
                }
            });
        });
        if r.should_close() {
            close = true;
        }
        if save {
            let RollDialog {
                dir, info, source, ..
            } = d;
            self.save_roll_info(&dir, info);
            if let Some(source) = source.filter(|&s| Some(s) != self.main_source()) {
                self.set_roll_source(source);
            }
        } else if close {
            // Skipping still writes the roll so the dialog doesn't come back.
            if d.new {
                let info = RollInfo {
                    name: folder_name(&d.dir),
                    ..Default::default()
                };
                self.save_roll_info(&d.dir, info);
            }
        } else {
            self.roll.dialog = Some(d);
        }
    }
}

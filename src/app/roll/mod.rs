//! Roll info (`NLP/roll.json`): the dialog shown when a folder is opened for
//! the first time, and the Projects screen listing every opened roll.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, vec2};

use super::jobs::{self, JobResult};
use super::widgets::{self, theme};
use super::{NlpApp, picker};
use crate::engine::settings::{FilmMetadata, Source};
use crate::engine::sidecar::{self, Flag, RollInfo};

mod cover;

use cover::cards::{RowAction, roll_card};
use cover::{grid_layout, pick_cover, pick_leads, render_cover_frame, roll_name};

#[derive(Default)]
pub struct RollState {
    /// Roll info of the open folder.
    pub info: Option<RollInfo>,
    pub dialog: Option<RollDialog>,
    /// "New roll" banner over the grid on a folder's first open: the draft
    /// name and film stock.
    pub banner: Option<RollDialog>,
    /// The welcome screen shows the Projects list instead.
    pub projects_open: bool,
    /// What the Projects screen shows per roll, loaded as rows come into view.
    pub covers: HashMap<PathBuf, RollCover>,
}

impl RollState {
    pub fn set_summary(
        &mut self,
        dir: &Path,
        exists: bool,
        info: Option<RollInfo>,
        count: usize,
        edited: Option<u64>,
    ) {
        if let Some(c) = self.covers.get_mut(dir) {
            c.exists = exists;
            c.info = info;
            c.count = count;
            c.edited = edited;
            c.loaded = true;
        }
    }

    pub fn set_frames(&mut self, ctx: &egui::Context, dir: &Path, frames: Vec<egui::ColorImage>) {
        // Gone when a roll opened or the row left the list in the meantime.
        let Some(c) = self.covers.get_mut(dir) else {
            return;
        };
        let opts = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
        c.frames = frames
            .into_iter()
            .enumerate()
            .map(|(i, img)| ctx.load_texture(format!("cover-{}-{i}", dir.display()), img, opts))
            .collect();
    }
}

/// One row of the Projects screen.
pub struct RollCover {
    /// Whether the summary has arrived; until then the row assumes the folder is there.
    loaded: bool,
    exists: bool,
    info: Option<RollInfo>,
    count: usize,
    edited: Option<u64>,
    frames: Vec<egui::TextureHandle>,
}

impl Default for RollCover {
    fn default() -> Self {
        Self {
            loaded: false,
            exists: true,
            info: None,
            count: 0,
            edited: None,
            frames: Vec::new(),
        }
    }
}

/// Frames on a roll's card: one large, two small.
const COVER_FRAMES: usize = 3;
/// Widest the Rolls grid gets.
const LIST_MAX_W: f32 = 1600.0;
/// Narrowest a card gets before the grid drops a column.
const CARD_MIN_W: f32 = 300.0;
const CARD_GAP: f32 = 14.0;
const CARD_PAD: f32 = 10.0;
const MOSAIC_GAP: f32 = 3.0;
const TEXT_GAP: f32 = 10.0;
const NAME_H: f32 = 20.0;
const META_H: f32 = 18.0;

pub struct RollDialog {
    pub dir: PathBuf,
    pub info: RollInfo,
    /// First open of the folder (title "New roll", Skip instead of Cancel).
    pub new: bool,
    /// The roll's scan source, when the dialog is for the open roll.
    pub source: Option<Source>,
}

/// The film / capture fields in two groups, short fields side by side.
/// Returns true on change.
pub fn film_fields(ui: &mut egui::Ui, id: &str, m: &mut FilmMetadata, notes: bool) -> bool {
    let mut changed = false;
    ui.push_id(id, |ui| {
        widgets::form_with(ui, FILM_LABEL_W, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                widgets::form_label(ui, "Film stock", "");
                let w = ui.available_width();
                changed |= widgets::stock_combo(ui, &mut m.film_stock, "Portra 400", w).changed();
            });
            changed |= widgets::form_text(ui, "ISO", &mut m.film_iso, "400");
            changed |= widgets::form_text(ui, "Shot at ISO", &mut m.shot_at_iso, "800 push");
            changed |= widgets::form_text(ui, "Developer", &mut m.developer, "C-41");

            group_heading(ui, "Camera");
            changed |= widgets::form_text(ui, "Make", &mut m.camera_make, "Nikon");
            changed |= widgets::form_text(ui, "Model", &mut m.camera_model, "FM2");
            changed |= widgets::form_text(ui, "Lens", &mut m.lens, "50mm f/1.8");
            changed |= widgets::form_text(ui, "Shutter", &mut m.shutter_speed, "1/125");
            changed |= widgets::form_text(ui, "Aperture", &mut m.aperture, "f/8");
            if notes {
                changed |= widgets::form_text(ui, "Notes", &mut m.development_notes, "");
            }
        });
    });
    changed
}

/// Label column of the film-detail forms: short labels, so narrower than the dialogs'.
const FILM_LABEL_W: f32 = 76.0;

/// A sub-heading between the groups of film fields.
fn group_heading(ui: &mut egui::Ui, title: &str) {
    widgets::form_heading(ui, title);
}

fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| dir.display().to_string())
}

impl NlpApp {
    /// Display name for the open roll: `roll.json`'s name, or its folder's basename.
    pub(super) fn roll_display_name(&self) -> Option<String> {
        self.folder
            .as_deref()
            .map(|dir| roll_name(dir, self.roll.info.as_ref()))
            .or_else(|| {
                self.roll
                    .info
                    .as_ref()
                    .map(|r| r.name.clone())
                    .filter(|n| !n.trim().is_empty())
            })
    }

    /// Open the roll info dialog for `dir`, pre-filled from its `roll.json`.
    pub fn open_roll_dialog(&mut self, dir: &Path, new: bool) {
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
    pub fn offer_new_roll(&mut self, dir: &Path) {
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
    pub fn roll_banner_ui(&mut self, ui: &mut egui::Ui) {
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
    pub fn roll_export_dir(&self) -> Option<PathBuf> {
        self.roll.info.as_ref().and_then(|r| r.export_dir.clone())
    }

    /// Remember a custom export folder (`None`: next to the scans), with
    /// the roll when a folder is open, else as the app default.
    pub fn set_export_dir(&mut self, dir: Option<PathBuf>) {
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
    pub fn save_roll_info(&mut self, dir: &Path, mut info: RollInfo) {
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

    pub fn roll_dialog_ui(&mut self, ctx: &egui::Context) {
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

    pub fn show_projects(&mut self) {
        self.roll.covers.clear();
        self.roll.projects_open = true;
    }

    /// Choose or create a folder and open it as a roll: its empty grid is
    /// where the Scan button lives.
    pub fn choose_new_roll(&mut self) {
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
    fn request_cover(&mut self, dir: &Path) {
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
    pub fn projects_ui(&mut self, ui: &mut egui::Ui) {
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

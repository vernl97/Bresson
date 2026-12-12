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
mod dialog;
mod projects;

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
pub(super) fn film_fields(ui: &mut egui::Ui, id: &str, m: &mut FilmMetadata, notes: bool) -> bool {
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
pub(super) fn group_heading(ui: &mut egui::Ui, title: &str) {
    widgets::form_heading(ui, title);
}

pub(super) fn folder_name(dir: &Path) -> String {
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
}

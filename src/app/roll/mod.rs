//! Roll info (`NLP/roll.json`): the dialog shown when a folder is opened for
//! the first time, and the Projects screen listing every opened roll.

use eframe::egui::{self, RichText, vec2};

use super::NlpApp;
use super::widgets::{self, theme};
use crate::engine::settings::FilmMetadata;

mod cover;
mod dialog;
mod projects;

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

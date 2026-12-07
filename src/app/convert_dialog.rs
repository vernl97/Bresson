//! Convert modal dialog, conversion option fields, and exposure variance prompt.

use eframe::egui::{self, RichText, Sense, vec2};

use super::{NlpApp, picker, widgets};
use crate::engine::settings::*;

/// State of the Convert dialog shown before a folder-view conversion.
pub struct ConvertDialog {
    pub targets: Vec<usize>,
    pub as_roll: bool,
    /// Conversion options, seeded from the first selected frame.
    pub settings: Settings,
}

/// One-line hint shown under the scan source.
pub(super) fn source_instructions(s: Source) -> &'static str {
    match s {
        Source::DigitalCamera => {
            "The film base is neutralised automatically, or sample the unexposed border."
        }
        Source::VueScanRaw => "Sample the film border, or leave the film base on Auto.",
        Source::TifScan => "TIF scans are not white balanced: the film base stays off.",
        Source::LinearScan => "Linear (gamma 1.0) scans are read as stored; no preparation needed.",
    }
}

/// The dye crosstalk matrix (generic C-41 or a bundled film) and its
/// strength. Colour negatives only.
pub fn crosstalk_ui(ui: &mut egui::Ui, s: &mut Settings) {
    if s.image_type != ImageType::Negative || s.is_monochrome() {
        return;
    }
    let films = crate::engine::presets::crosstalk_profiles();
    let mut pick = films
        .iter()
        .position(|p| p.id == s.crosstalk)
        .map_or(0, |i| i + 1);
    let all: Vec<usize> = (0..=films.len()).collect();
    if widgets::fl_combo(
        ui,
        "Crosstalk",
        &mut pick,
        &all,
        |i| {
            if i == 0 {
                "Generic C-41"
            } else {
                films[i - 1].name
            }
        },
        "Unmixes the dyes' leakage into each other's channels. Film matrices are read off \
         spec sheets for a narrowband scanner (approx); Generic is the engine's own.",
    ) {
        s.crosstalk = if pick == 0 {
            String::new()
        } else {
            films[pick - 1].id.to_string()
        };
    }
    widgets::Slider::new("Crosstalk strength", &mut s.crosstalk_strength, 0.0..=150.0)
        .default(100.0)
        .tip("Percent of the crosstalk correction: 0 is off, more separates colours further")
        .show(ui);
}

/// The flat-field input: a frame of the bare light source or clear film
/// leader, shot like the negatives. Shows the file name with Choose / Clear.
pub fn flat_field_ui(
    ui: &mut egui::Ui,
    flat: &mut Option<std::path::PathBuf>,
    start: Option<&std::path::Path>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (col, _) =
            ui.allocate_exact_size(vec2(widgets::FORM_LABEL_W + 11.0, 28.0), Sense::hover());
        let mut label_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        label_ui
            .label(RichText::new("Flat field").color(theme::MUTED))
            .on_hover_text(
                "A frame of the bare light source (or clear film leader) shot with the same camera, \
                 lens and light. Divides out uneven light and lens falloff.",
            );
        let name = flat
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "None".into());
        ui.label(RichText::new(name).color(theme::TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if flat.is_some() && ui.add(widgets::ghost("Clear")).clicked() {
                *flat = None;
            }
            if ui.add(widgets::ghost("Choose…")).clicked()
                && let Some(p) = picker::pick_files(start).into_iter().next()
            {
                *flat = Some(p);
            }
        });
    });
}

/// The conversion options of the folder Convert dialog.
pub fn conversion_fields(ui: &mut egui::Ui, s: &mut Settings, start: Option<&std::path::Path>) {
    widgets::form(ui, |ui| {
        widgets::form_heading(ui, "Scan");
        widgets::fl_combo(
            ui,
            "Image type",
            &mut s.image_type,
            ImageType::ALL,
            ImageType::label,
            "",
        );
        if widgets::fl_combo(
            ui,
            "Scan source",
            &mut s.source,
            Source::ALL,
            Source::label,
            "",
        ) {
            s.film_base = s.source.default_film_base();
        }
        ui.horizontal(|ui| {
            ui.add_space(widgets::FORM_LABEL_W + 11.0);
            ui.add(
                egui::Label::new(
                    RichText::new(source_instructions(s.source))
                        .small()
                        .color(theme::FAINT),
                )
                .wrap(),
            );
        });
        widgets::form_heading(ui, "Print");
        widgets::fl_combo(
            ui,
            "White balance",
            &mut s.wb_mode,
            WbMode::ALL,
            WbMode::label,
            "",
        );
        widgets::fl_combo(
            ui,
            "Colour model",
            &mut s.color_model,
            ColorModel::ALL,
            ColorModel::label,
            "Basic: neutral · Frontier: teal-blues, golden yellows, warm skin · Noritsu: cleaner and cooler · B+W: monochrome · None: no calibration",
        );
        ui.add_space(6.0);
        widgets::checkbox(ui, &mut s.auto_crop, "Auto-crop frames").on_hover_text(
            "Find each uncropped frame inside the film rebate and holder, and straighten it",
        );
        if widgets::form_disclosure(ui, "Film base and dye correction", false) {
            ui.add_space(4.0);
            crosstalk_ui(ui, s);
            widgets::fl_combo(
                ui,
                "Film base",
                &mut s.film_base,
                FilmBase::ALL,
                FilmBase::label,
                "Neutralises the orange mask before analysis. Sampled uses each frame's own border sample.",
            );
            flat_field_ui(ui, &mut s.flat_field, start);
        }
    });
}

use widgets::theme;

impl NlpApp {
    pub fn open_convert_dialog(&mut self, targets: Vec<usize>, as_roll: bool) {
        let Some(&first) = targets.first() else {
            return;
        };
        let settings = self
            .frames
            .get(first)
            .map_or_else(|| self.defaults.settings.clone(), |f| f.sc.settings.clone());
        self.convert_dialog = Some(ConvertDialog {
            as_roll: as_roll && targets.len() > 1,
            targets,
            settings,
        });
    }

    /// The Convert dialog for `targets`, balancing them as a roll by default
    /// only when they are the whole roll: a few frames make a poor roll.
    pub fn open_convert_for(&mut self, targets: Vec<usize>) {
        let whole = targets.len() == self.frames.len();
        self.open_convert_dialog(targets, whole);
    }

    pub fn convert_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.convert_dialog.take() else {
            return;
        };
        let (mut go, mut cancel) = (false, false);
        let count = d.targets.len();
        let r = widgets::modal(ctx, "convert_modal", 420.0, |ui| {
            let title = match (d.as_roll, count) {
                (true, n) => format!("Convert {n} frames as a roll"),
                (false, 1) => "Convert 1 frame".to_string(),
                (false, n) => format!("Convert {n} frames"),
            };
            ui.label(
                RichText::new(title)
                    .font(theme::medium(16.0))
                    .color(theme::TEXT),
            );
            ui.add_space(16.0);
            let start = d
                .targets
                .first()
                .and_then(|&i| self.frames[i].path.parent().map(|p| p.to_path_buf()));
            conversion_fields(ui, &mut d.settings, start.as_deref());
            if count > 1 {
                ui.add_space(4.0);
                widgets::checkbox(ui, &mut d.as_roll, "Balance as a roll")
                    .on_hover_text("Analyse the frames together for one consistent roll balance");
            }
            if d.as_roll {
                widgets::form(ui, |ui| {
                    widgets::fl_combo(
                        ui,
                        "Roll process",
                        &mut d.settings.roll_mode,
                        RollMode::ALL,
                        RollMode::label,
                        "Both use the film's channel slopes from the roll. Lab: each frame's own colour and density, like a lab scanner · Darkroom: the whole roll at one colour balance and one exposure",
                    );
                });
            }
            ui.add_space(22.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(widgets::primary("Convert").min_size(vec2(96.0, 30.0)))
                    .clicked()
                    || (!ui.ctx().egui_wants_keyboard_input()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    go = true;
                }
                if ui
                    .add(widgets::ghost("Cancel").min_size(vec2(80.0, 30.0)))
                    .clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    cancel = true;
                }
            });
        });
        if go {
            for &i in &d.targets {
                self.apply_conversion_options(i, &d.settings);
            }
            self.convert(d.targets, d.as_roll);
        } else if !(cancel || r.should_close()) {
            self.convert_dialog = Some(d);
        }
    }

    /// Copies the Convert-dialog options into frame `i`'s settings.
    pub fn apply_conversion_options(&mut self, i: usize, o: &Settings) {
        let s = &mut self.frames[i].sc.settings;
        let (was_type, was_model) = (s.image_type, s.color_model);
        (s.image_type, s.source, s.color_model, s.film_base) =
            (o.image_type, o.source, o.color_model, o.film_base);
        s.flat_field = o.flat_field.clone();
        (s.crosstalk, s.crosstalk_strength) = (o.crosstalk.clone(), o.crosstalk_strength);
        (s.wb_mode, s.roll_mode, s.auto_crop) = (o.wb_mode, o.roll_mode, o.auto_crop);
        if s.image_type != was_type && s.image_type != ImageType::Negative {
            s.apply_positive_defaults();
            s.wb_mode = o.wb_mode;
        }
        if s.color_model != was_model && s.is_monochrome() {
            s.apply_mono_defaults();
            s.wb_mode = o.wb_mode;
        }
        self.mark_changed(i);
    }

    /// The plugin's "Large Exposure Variance Detected" prompt (`L22_1`).
    pub fn exposure_prompt_ui(&mut self, ctx: &egui::Context) {
        let Some((items, spread)) = self.exposure_prompt.take() else {
            return;
        };
        let (mut go, mut cancel) = (false, false);
        let r = widgets::modal(ctx, "exposure_variance_modal", 420.0, |ui| {
            ui.label(
                RichText::new("Large exposure variance detected")
                    .font(theme::medium(16.0))
                    .color(theme::TEXT),
            );
            ui.add_space(12.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "The exposure metadata of these frames differs by up to {spread:.1} EV. \
                         This happens when exposure wasn't fixed during digital capture, or when \
                         other tools overwrote the scans' EXIF exposure data.\n\n\
                         You can continue without adjusting for exposure, but the results may \
                         not be as accurate."
                    ))
                    .color(theme::MUTED),
                )
                .wrap(),
            );
            ui.add_space(22.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(widgets::primary("Continue without exposure data"))
                    .clicked()
                {
                    go = true;
                }
                if ui
                    .add(widgets::ghost("Cancel").min_size(vec2(80.0, 30.0)))
                    .clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    cancel = true;
                }
            });
        });
        if go {
            // The paused pass was counted done when it stopped: count this one in.
            self.convert_started(items.len());
            self.jobs
                .spawn(move || super::jobs::convert(items, true, false));
        } else if !(cancel || r.should_close()) {
            self.exposure_prompt = Some((items, spread));
        }
    }
}

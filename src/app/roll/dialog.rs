//! The roll dialog and its banner: naming a roll, its film stock and
//! metadata, and saving `NLP/roll.json`.

use eframe::egui::{self, RichText};

use super::*;
use crate::engine::settings::Source;
use crate::session::{Action, RollDialog};

impl NlpApp {
    /// The "New roll" banner: the film stock inline, the rest in the
    /// roll dialog. Dismissing it keeps the folder name as the roll name.
    pub(crate) fn roll_banner_ui(&mut self, ui: &mut egui::Ui) {
        let Some(mut d) = self.session.roll.banner.take() else {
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
            self.dispatch(Action::SaveRollInfo { dir, info });
        } else if more {
            self.session.roll.dialog = Some(d);
        } else {
            self.session.roll.banner = Some(d);
        }
    }

    pub(crate) fn roll_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.session.roll.dialog.take() else {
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
            self.dispatch(Action::ConfirmRollDialog { dir, info, source });
        } else if close {
            // Skipping still writes the roll so the dialog doesn't come back.
            if d.new {
                self.dispatch(Action::DismissNewRollDialog { dir: d.dir });
            }
        } else {
            self.session.roll.dialog = Some(d);
        }
    }
}

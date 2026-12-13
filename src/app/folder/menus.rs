//! The Folder View's menus and state: the more menu, the bottom bar and the
//! empty-roll panel.

use eframe::egui::{self, RichText};

use super::super::NlpApp;
use super::super::widgets::{self, theme};
use crate::session::{Action, RollPass};

impl NlpApp {
    pub(super) fn folder_more_menu(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        _shown: &[usize],
        scope: &[usize],
        convert_targets: &[usize],
        converted: bool,
    ) {
        let cmd = egui::Modifiers::COMMAND;
        let key_text = |m, k| RichText::new(widgets::shortcut(ctx, m, k)).color(theme::FAINT);
        ui.set_min_width(220.0);
        if ui.button("Open folder…").clicked() {
            self.choose_folder();
        }
        if ui.button("Open images…").clicked() {
            self.choose_files();
        }
        ui.separator();
        if ui
            .add(egui::Button::new("Select all").shortcut_text(key_text(cmd, egui::Key::A)))
            .clicked()
        {
            self.dispatch(Action::SelectAllShown);
        }
        if ui
            .add_enabled(
                self.session.selected.len() == 1,
                egui::Button::new("Copy settings").shortcut_text(key_text(cmd, egui::Key::C)),
            )
            .on_disabled_hover_text("Select one frame to copy from")
            .clicked()
        {
            self.dispatch(Action::CopySettings);
        }
        if ui
            .add_enabled(
                self.session.clipboard.is_some() && !self.session.selected.is_empty(),
                egui::Button::new("Paste settings").shortcut_text(key_text(cmd, egui::Key::V)),
            )
            .on_disabled_hover_text("Copy a frame's settings, then select where to paste them")
            .clicked()
        {
            self.dispatch(Action::PasteSettings);
        }
        ui.separator();
        if ui
            .add_enabled(
                !convert_targets.is_empty(),
                egui::Button::new(if converted {
                    "Re-convert…"
                } else {
                    "Convert…"
                }),
            )
            .on_hover_text(
                "Analyse the selection, or else the frames on show, with new conversion options",
            )
            .clicked()
        {
            self.dispatch(Action::OpenConvertFor {
                targets: convert_targets.to_vec(),
            });
        }
        if ui
            .add_enabled(!scope.is_empty(), egui::Button::new("Contact sheet"))
            .on_hover_text(
                "Save a JPEG contact sheet of the same frames Export would take, in the NLP folder",
            )
            .clicked()
        {
            self.dispatch(Action::MakeContactSheet {
                indices: scope.to_vec(),
            });
        }
        ui.separator();
        let mut neg = self.grid.negatives;
        if ui
            .add(
                egui::Button::selectable(neg, "Show negatives")
                    .shortcut_text(RichText::new("hold N").color(theme::FAINT)),
            )
            .clicked()
        {
            neg = !neg;
            self.grid.negatives = neg;
        }
        if ui
            .add(
                egui::Button::new("Keyboard shortcuts")
                    .shortcut_text(RichText::new("?").color(theme::FAINT)),
            )
            .clicked()
        {
            self.shortcuts_open = true;
        }
    }

    pub(super) fn folder_bottom_bar_ui(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("folder_status")
            .exact_size(34.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // Left: what's selected and what to do with it, or a hint.
                    if !self.session.selected.is_empty() {
                        self.selection_strip_ui(ui);
                    } else if !self.session.frames.is_empty() {
                        let waiting = self
                            .session
                            .frames
                            .iter()
                            .filter(|f| !f.sc.is_converted())
                            .count();
                        let hint = if waiting > 0 && !self.session.auto_busy() {
                            format!("{waiting} not converted · Space to preview · ? for shortcuts")
                        } else {
                            "Space to preview · ? for shortcuts".to_string()
                        };
                        ui.label(RichText::new(hint).small().color(theme::MUTED));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let tiny =
                            |t: &str| RichText::new(t.to_owned()).small().color(theme::MUTED);
                        widgets::mini_slider(ui, &mut self.thumb_size, 110.0..=340.0, 90.0)
                            .on_hover_text("Thumbnail size");
                        ui.label(tiny("Size"));
                        let conv = self.session.auto.progress;
                        if self.session.auto_busy() || conv.running() {
                            ui.add_space(12.0);
                            if self.session.auto_pending()
                                && ui
                                    .add(egui::Button::new(tiny("Stop")).frame(false))
                                    .on_hover_text("Stop converting new frames by themselves")
                                    .clicked()
                            {
                                self.dispatch(Action::StopAuto);
                            }
                            let label = if self.session.auto.roll_pass == RollPass::Running {
                                "Balancing the roll…".to_string()
                            } else {
                                format!(
                                    "Converting {}/{}",
                                    conv.done.min(conv.total),
                                    conv.total.max(1)
                                )
                            };
                            ui.add(
                                egui::ProgressBar::new(conv.fraction())
                                    .desired_width(120.0)
                                    .desired_height(4.0)
                                    .fill(theme::ACCENT),
                            );
                            ui.label(RichText::new(label).small().color(theme::MUTED));
                        }
                        let ex = self.session.export_progress;
                        if ex.running() {
                            ui.add_space(12.0);
                            ui.add(
                                egui::ProgressBar::new(ex.fraction())
                                    .desired_width(120.0)
                                    .desired_height(4.0)
                                    .fill(theme::ACCENT),
                            );
                            ui.label(
                                RichText::new(format!("Exporting {}/{}", ex.done, ex.total))
                                    .small()
                                    .color(theme::MUTED),
                            );
                        }
                    });
                });
            });
    }

    pub(super) fn empty_roll_ui(&self, ui: &mut egui::Ui) {
        ui.add_space((ui.available_height() * 0.35).max(24.0));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("No scans in this roll yet").font(theme::medium(16.0)));
            ui.label(
                RichText::new("Drop scans here, or scan film into it with Scan.")
                    .color(theme::MUTED),
            );
        });
    }
}

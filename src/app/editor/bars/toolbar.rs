//! The frame's top bar and the ⋯ menu behind it.

use eframe::egui::{self, RichText, Sense, vec2};

use super::super::HistView;
use crate::app::NlpApp;
use crate::app::widgets::{self, Icon, icon_button, theme};
use crate::engine::settings::Settings;
use crate::session::Action;

impl NlpApp {
    /// The frame's bar, built like the grid's: where you are on the left,
    /// what goes out of the roll in the far corner.
    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        let ctx = ui.ctx().clone();
        let cropping = self.editor.crop().is_some();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let back_tip = if self.session.single_mode {
                "Close image (Esc)"
            } else {
                "Grid view (Esc)"
            };
            if widgets::bar_button(ui, Icon::Grid, back_tip, false, true, None).clicked() {
                self.dispatch(Action::LeaveEditor);
                return;
            }
            if !self.session.single_mode
                && let Some(roll) = self.session.roll_display_name()
            {
                let back = ui.scope(|ui| {
                    ui.set_max_width(220.0);
                    ui.add(
                        egui::Label::new(RichText::new(roll).color(theme::MUTED))
                            .truncate()
                            .sense(Sense::click()),
                    )
                    .on_hover_text("Back to the roll")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                });
                if back.inner {
                    self.dispatch(Action::LeaveEditor);
                    return;
                }
                ui.label(RichText::new("/").color(theme::MUTED));
            }
            // The frame's place in the roll, as "03 / 12"; its filename follows, secondary.
            let n = self.session.frames.len();
            let counter = if n > 1 {
                format!("{:02} / {}", i + 1, n)
            } else {
                format!("{:02}", i + 1)
            };
            ui.label(RichText::new(counter).font(theme::medium(13.5)));
            let name = self.session.frames[i].name.clone();
            ui.scope(|ui| {
                ui.set_max_width(240.0);
                ui.add(
                    egui::Label::new(RichText::new(name).small().color(theme::MUTED)).truncate(),
                );
            });
            // The frame's own stock, else the one it inherits from the roll.
            let stock = Some(self.session.frames[i].sc.metadata.film_stock.clone())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    self.session
                        .roll
                        .info
                        .as_ref()
                        .map(|r| r.metadata.film_stock.clone())
                        .filter(|s| !s.trim().is_empty())
                });
            ui.add_space(6.0);
            // The chip is always there: with no stock yet it invites one.
            let empty = stock.is_none();
            let label = stock.as_deref().unwrap_or("Add film stock");
            let tip = if empty {
                "Add a film stock · click for film & roll details"
            } else {
                "Film stock · click for film & roll details"
            };
            if widgets::dropdown_chip(ui, label, empty, !cropping, tip).clicked() && !cropping {
                self.editor.film_open = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Crop & straighten has its own Done and Cancel; nothing leaves meanwhile.
                if !cropping {
                    let tip = format!(
                        "Export a positive copy of this frame ({})",
                        widgets::shortcut(&ctx, egui::Modifiers::COMMAND, egui::Key::E)
                    );
                    if ui
                        .add(widgets::primary("Export").min_size(vec2(88.0, 0.0)))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.dispatch(Action::OpenExportDialog { targets: vec![i] });
                    }
                    let more = icon_button(
                        ui,
                        Icon::More,
                        "Copy, paste, defaults and more",
                        false,
                        true,
                    );
                    egui::Popup::menu(&more).show(|ui| self.defaults_menu(ui, i, s));
                }
                if self.editor.is_loading() || self.session.jobs.busy() > 0 {
                    ui.add_space(8.0);
                    ui.add(egui::Spinner::new().size(14.0).color(theme::MUTED));
                }
            });
        });
    }

    /// The top bar's ⋯ menu: copy / paste, defaults, film details and unconvert.
    fn defaults_menu(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        let ctx = ui.ctx().clone();
        let cmd = egui::Modifiers::COMMAND;
        let key = |m, k| RichText::new(widgets::shortcut(&ctx, m, k)).color(theme::MUTED);
        let paste = self.session.clipboard.is_some();
        if ui
            .add(egui::Button::new("Copy settings").shortcut_text(key(cmd, egui::Key::C)))
            .clicked()
        {
            self.dispatch(Action::CopySettings);
            ui.close();
        }
        if ui
            .add_enabled(
                paste,
                egui::Button::new("Paste settings").shortcut_text(key(cmd, egui::Key::V)),
            )
            .clicked()
        {
            self.dispatch(Action::PasteSettingsTo { indices: vec![i] });
        }
        if ui
            .add_enabled(
                paste,
                egui::Button::new("Paste to every frame")
                    .shortcut_text(key(cmd | egui::Modifiers::SHIFT, egui::Key::V)),
            )
            .on_hover_text("Sync the copied edit to the whole roll")
            .clicked()
        {
            self.dispatch(Action::PasteSettingsTo {
                indices: (0..self.session.frames.len()).collect(),
            });
        }
        ui.separator();
        if ui
            .button("Save as default")
            .on_hover_text("New frames start with these settings")
            .clicked()
        {
            // Like the plugin's saved defaults, leave out the frame's
            // source, colour model and crosstalk.
            let mut d = s.clone();
            d.keep_frame_fields(&Settings {
                image_type: d.image_type,
                film_base: d.film_base,
                film_base_sample: d.film_base_sample,
                ..Settings::default()
            });
            self.session.defaults.settings = d;
            let _ = crate::engine::sidecar::save_defaults(&self.session.defaults);
            self.session.toast("Saved as default settings", false);
            ui.close();
        }
        if ui
            .button("Apply default")
            .on_hover_text("Replace this frame's edits with the saved default")
            .clicked()
        {
            let keep = s.clone();
            *s = self.session.defaults.settings.clone();
            s.keep_frame_fields(&keep);
            self.session.refresh_wb(i, s);
            ui.close();
        }
        ui.separator();
        if ui
            .button("Film & roll…")
            .on_hover_text("Film details for the EXIF, and roll analysis")
            .clicked()
        {
            self.editor.film_open = true;
            ui.close();
        }
        let curves = self.editor.hist_view == HistView::Curves;
        if ui
            .selectable_label(curves, "Show print curves")
            .on_hover_text("Plot the per-channel print curves in place of the histogram")
            .clicked()
        {
            self.editor.hist_view = if curves {
                HistView::Histogram
            } else {
                HistView::Curves
            };
            ui.close();
        }
        if ui
            .add(
                egui::Button::new("Keyboard shortcuts")
                    .shortcut_text(RichText::new("?").color(theme::MUTED)),
            )
            .clicked()
        {
            self.shortcuts_open = true;
            ui.close();
        }
        if self.session.frames[i].sc.is_converted()
            && ui
                .button("Re-convert…")
                .on_hover_text("Choose the conversion options and analyse this frame again")
                .clicked()
        {
            self.session.frames[i].sc.settings = s.clone();
            self.dispatch(Action::OpenConvertDialog {
                targets: vec![i],
                as_roll: false,
            });
            ui.close();
        }
        if self.session.frames[i].sc.is_converted()
            && ui
                .button("Unconvert")
                .on_hover_text("Discard the analysis for this frame")
                .clicked()
        {
            self.dispatch(Action::Unconvert { indices: vec![i] });
            ui.close();
        }
    }
}

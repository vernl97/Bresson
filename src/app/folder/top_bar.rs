//! The Folder View's top bar: breadcrumb, filter tabs and their actions,
//! the film stock chip and the dismissible banners.

use eframe::egui::{self, RichText, Sense, pos2, vec2};

use super::super::NlpApp;
use super::super::widgets::{self, Icon, icon_button, theme};
use crate::session::{Action, GridFilter};

impl NlpApp {
    /// Slim notices under the top bar, each dismissible.
    pub(super) fn banners_ui(&mut self, ui: &mut egui::Ui) {
        let Some(spread) = self.session.auto.exposure_note else {
            return;
        };
        egui::Panel::top("folder_banner")
            .exact_size(32.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    widgets::paint_icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            ui.cursor().min + vec2(7.0, 0.0),
                            vec2(14.0, 14.0),
                        ),
                        Icon::Warn,
                        theme::WARN,
                    );
                    ui.add_space(18.0);
                    ui.label(
                        RichText::new(format!(
                            "Exposures vary by {spread:.1} EV, so the roll was balanced by the images instead"
                        ))
                        .small()
                        .color(theme::MUTED),
                    );
                    if ui.small_button("Use exposure data").clicked() {
                        self.dispatch(Action::DismissExposureNote);
                        self.dispatch(Action::Convert {
                            indices: (0..self.session.frames.len()).collect(),
                            as_roll: true,
                        });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, "Dismiss", false, true).clicked() {
                            self.dispatch(Action::DismissExposureNote);
                        }
                    });
                });
            });
    }

    pub(super) fn folder_top_bar_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::top("folder_top")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    self.folder_breadcrumb_ui(ui);
                    self.folder_filter_tabs_ui(ui);
                    self.folder_top_bar_actions_ui(ui, ctx);
                });
            });
    }

    pub(super) fn folder_breadcrumb_ui(&mut self, ui: &mut egui::Ui) {
        let back = ui
            .add(egui::Button::new(RichText::new("‹  Rolls").color(theme::MUTED)).frame(false))
            .on_hover_text("Back to all rolls")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if back.clicked() {
            self.dispatch(Action::CloseToProjects);
        }
        if let Some(f) = self.session.folder.clone() {
            ui.label(RichText::new("/").color(theme::FAINT));
            let name = self
                .session
                .roll_display_name()
                .unwrap_or_else(|| f.display().to_string());
            ui.scope(|ui| {
                ui.set_max_width(280.0);
                let label =
                    egui::Label::new(RichText::new(name).font(theme::medium(13.5))).truncate();
                if self.session.single_mode {
                    ui.add(label).on_hover_text(f.display().to_string());
                } else if ui
                    .add(label.sense(Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{}\nClick for roll info: film, camera, notes",
                        f.display()
                    ))
                    .clicked()
                {
                    self.dispatch(Action::OpenRollDialog {
                        dir: f.clone(),
                        new: false,
                    });
                }
            });
            self.film_stock_chip(ui, &f);
        }
        self.source_chip(ui);
    }

    pub(super) fn folder_filter_tabs_ui(&mut self, ui: &mut egui::Ui) {
        if self.session.frames.is_empty() {
            return;
        }
        let (picks, unflagged, rejected) = self.session.filter_counts();
        ui.add_space(14.0);
        let n = self.session.frames.len();
        let tabs = [
            (
                GridFilter::All,
                format!("All {n}"),
                "Every frame of the roll",
                true,
            ),
            (
                GridFilter::Picks,
                format!("Picks {picks}"),
                "Frames picked with P",
                true,
            ),
            // Only once culling has begun: until then it is All.
            (
                GridFilter::Unflagged,
                format!("Unflagged {unflagged}"),
                "Frames still to decide on",
                unflagged < n,
            ),
            (
                GridFilter::Rejected,
                format!("Rejected {rejected}"),
                "Frames rejected with X, left out of exports",
                rejected > 0,
            ),
        ];
        for (f, label, tip, show) in tabs {
            if !show && self.session.filter != f {
                continue;
            }
            if filter_tab(ui, self.session.filter == f, &label)
                .on_hover_text(tip)
                .clicked()
            {
                self.dispatch(Action::SetFilter { filter: f });
            }
        }
    }

    pub(super) fn folder_top_bar_actions_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let cmd = egui::Modifiers::COMMAND;
        // Export, Convert and the contact sheet act on the selection, or else
        // on the frames on show. Selection changes their scope, never their place.
        let shown = self.session.shown_frames();
        let scope = self.session.export_scope();
        let export_label = self.session.export_label();
        let skipped = self.session.rejects_skipped();
        let convert_targets = if self.session.selected.is_empty() {
            shown.clone()
        } else {
            self.session.sel_vec()
        };
        let converted = convert_targets
            .iter()
            .all(|&i| self.session.frames[i].sc.is_converted());

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !self.session.frames.is_empty() {
                let mut tip = format!(
                    "Export positive copies ({})",
                    widgets::shortcut(ctx, cmd, egui::Key::E)
                );
                if skipped > 0 {
                    tip.push_str(&format!(
                        "\nLeaves out {skipped} rejected frame{}",
                        if skipped == 1 { "" } else { "s" }
                    ));
                }
                if ui
                    .add_enabled(
                        !scope.is_empty(),
                        widgets::primary(&export_label).min_size(vec2(88.0, 0.0)),
                    )
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.dispatch(Action::OpenExportDialog {
                        targets: scope.clone(),
                    });
                }
            }
            let r = icon_button(ui, Icon::More, "More", false, true);
            egui::Popup::menu(&r).show(|ui| {
                self.folder_more_menu(ui, ctx, &shown, &scope, &convert_targets, converted);
            });
            // Fixed slot so the buttons don't shift when jobs start/finish.
            let (slot, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            if self.session.jobs.busy() > 0 {
                ui.put(slot, egui::Spinner::new().size(14.0).color(theme::MUTED));
            }
        });
    }

    pub(super) fn film_stock_chip(&mut self, ui: &mut egui::Ui, folder: &std::path::Path) {
        // The film stock reads with the name and opens the same dialog.
        let stock = self
            .session
            .roll
            .info
            .as_ref()
            .map(|r| r.metadata.film_stock.clone())
            .filter(|s| !s.trim().is_empty());
        // The chip is always there: with no stock yet it invites one.
        let empty = stock.is_none();
        let label = stock.as_deref().unwrap_or("Add film stock");
        let tip = if empty {
            "Add a film stock · click for roll info"
        } else {
            "Film stock · click for roll info"
        };
        if widgets::dropdown_chip(ui, label, empty, true, tip).clicked() {
            self.dispatch(Action::OpenRollDialog {
                dir: folder.to_path_buf(),
                new: false,
            });
        }
    }
}

/// A filter tab in the top bar: text that sits on a soft pill when active.
fn filter_tab(ui: &mut egui::Ui, on: bool, label: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(12.5),
        if on { theme::TEXT } else { theme::MUTED },
    );
    let (rect, resp) = ui.allocate_exact_size(g.size() + vec2(20.0, 10.0), Sense::click());
    let p = ui.painter();
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hot"), resp.hovered(), 0.1);
    if on {
        p.rect_filled(rect, rect.height() / 2.0, theme::SURFACE);
    } else if t > 0.0 {
        p.rect_filled(
            rect,
            rect.height() / 2.0,
            theme::HOVER.gamma_multiply(0.5 * t),
        );
    }
    let col = if on || resp.hovered() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    p.galley_with_override_text_color(
        pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0),
        g,
        col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

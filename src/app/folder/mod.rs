//! Folder View: browse a folder of scans, convert (individually or as a roll)
//! and batch-edit / export the selection.

use eframe::egui::{self, Color32, RichText, Sense, vec2};

use super::NlpApp;
use super::widgets::{self, Icon, theme};
use crate::engine::settings::*;
use crate::session::{Action, source_instructions, source_short};

mod menus;
mod shortcuts;
mod top_bar;

impl NlpApp {
    /// The roll's scan source, detected from the files: shows what was
    /// found and sets the source of every frame.
    pub fn source_chip(&mut self, ui: &mut egui::Ui) {
        let counts = self.session.source_counts();
        let Some(&(main, _)) = counts.first() else {
            return;
        };
        // Detected and rarely changed, so it lives in Roll info. The bar only
        // shows it when the roll is mixed, or a single file has no roll to open.
        if counts.len() == 1 && !self.session.single_mode {
            return;
        }
        let text = match counts.len() {
            1 => source_short(main).to_string(),
            n => format!("{} +{}", source_short(main), n - 1),
        };
        let r = ui
            .add(
                egui::Button::new(RichText::new(text).small().color(theme::MUTED))
                    .corner_radius(10.0)
                    .min_size(vec2(0.0, 20.0)),
            )
            .on_hover_text(
                "Scan source, detected from the files. Click to change it for the roll.",
            );
        egui::Popup::menu(&r).show(|ui| {
            ui.set_width(270.0);
            ui.label(RichText::new("Scan source").small().color(theme::MUTED));
            for &(s, n) in &counts {
                ui.label(format!("{n} × {}", s.label()));
            }
            ui.separator();
            ui.label(
                RichText::new("Set for the whole roll")
                    .small()
                    .color(theme::MUTED),
            );
            for &s in Source::ALL {
                let only = counts.len() == 1 && main == s;
                if ui.selectable_label(only, s.label()).clicked() && !only {
                    self.dispatch(Action::SetRollSource { source: s });
                }
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(source_instructions(main))
                    .small()
                    .color(theme::FAINT),
            );
        });
    }

    /// Start screen shown when there are no projects yet.
    pub(super) fn welcome_ui(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                let avail = ui.max_rect();
                let zone_w = (avail.width() - 64.0).clamp(280.0, 520.0);
                let zone_h = (avail.height() * 0.26).clamp(150.0, 210.0);
                let content_h = 64.0 + 24.0 + zone_h + 16.0 + 28.0 + 12.0 + 18.0;
                ui.add_space(((avail.height() - content_h) * 0.45).max(24.0));
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("NLP Studio")
                            .font(theme::medium(26.0))
                            .color(theme::TEXT),
                    );
                    ui.label(RichText::new("Film negative conversion").color(theme::MUTED));
                    ui.add_space(24.0);

                    let (zone, resp) = ui.allocate_exact_size(vec2(zone_w, zone_h), Sense::click());
                    let p = ui.painter();
                    let (fill, stroke, fg) = if resp.hovered() {
                        (
                            theme::PANEL,
                            egui::Stroke::new(1.0, Color32::from_white_alpha(28)),
                            theme::TEXT,
                        )
                    } else {
                        (
                            Color32::TRANSPARENT,
                            egui::Stroke::new(1.0, Color32::from_white_alpha(20)),
                            theme::MUTED,
                        )
                    };
                    p.rect(zone, 14.0, fill, stroke, egui::StrokeKind::Inside);
                    let c = zone.center();
                    widgets::paint_icon(
                        p,
                        egui::Rect::from_center_size(c - vec2(0.0, 26.0), vec2(34.0, 34.0)),
                        Icon::Folder,
                        fg,
                    );
                    p.text(
                        c + vec2(0.0, 14.0),
                        egui::Align2::CENTER_CENTER,
                        "Drop a folder or scans here",
                        theme::medium(15.0),
                        theme::TEXT,
                    );
                    p.text(
                        c + vec2(0.0, 36.0),
                        egui::Align2::CENTER_CENTER,
                        "or click to browse",
                        egui::FontId::proportional(12.5),
                        theme::MUTED,
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        self.choose_anything();
                    }

                    ui.add_space(16.0);
                    if ui
                        .add(widgets::ghost("New roll…"))
                        .on_hover_text("Choose or create a folder, then scan film into it")
                        .clicked()
                    {
                        self.choose_new_roll();
                    }
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(
                            "Camera RAW · TIFF · JPEG · PNG, or scan film into a new roll",
                        )
                        .small()
                        .color(theme::FAINT),
                    );
                });
            });
        widgets::drop_overlay(ui.ctx());
    }

    pub fn folder_ui(&mut self, ui: &mut egui::Ui) {
        self.open_shortcut(ui.ctx());
        let ctx = ui.ctx().clone();
        self.folder_shortcuts(&ctx);

        self.folder_top_bar_ui(ui, &ctx);
        self.roll_banner_ui(ui);
        self.banners_ui(ui);
        self.folder_bottom_bar_ui(ui);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                if self.session.frames.is_empty() {
                    self.empty_roll_ui(ui);
                } else {
                    self.grid(ui);
                    self.quick_look_ui(ui);
                }
            });
    }

    /// Cmd+O, on the start screens as well as in a roll.
    pub(super) fn open_shortcut(&mut self, ctx: &egui::Context) {
        let busy = ctx.egui_wants_keyboard_input() || self.modal_open();
        if !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.choose_anything();
        }
    }
}

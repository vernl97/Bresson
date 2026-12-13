//! The strip under the canvas: compare, flags, turns and zoom.

use eframe::egui::{self, vec2};

use super::super::canvas::ZoomReq;
use crate::app::NlpApp;
use crate::app::widgets::{self, Icon, icon_button, icon_button_tinted, theme};
use crate::engine::sidecar::Flag;
use crate::session::Action;

impl NlpApp {
    /// The strip under the canvas: compare and flags on the left, zoom on the
    /// right. The frame counter lives in the top bar; arrow keys and the
    /// filmstrip cover navigation.
    pub(crate) fn view_bar(&mut self, ui: &mut egui::Ui, i: usize) {
        #[derive(Clone, Copy, PartialEq)]
        enum Preset {
            Fit,
            One,
            Other,
        }
        let full = self.full_scale();
        let preset = match self.editor.zoom {
            None => Preset::Fit,
            Some(z) if (z / full - 1.0).abs() < 0.01 => Preset::One,
            Some(_) => Preset::Other,
        };
        ui.horizontal_centered(|ui| {
            let toggle = |ui: &mut egui::Ui, label: &str, on: bool, tip: &str| {
                let g = ui.painter().layout_no_wrap(
                    label.to_string(),
                    theme::medium(11.5),
                    theme::TEXT,
                );
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(g.size().x + 16.0, 28.0), egui::Sense::click());
                if on {
                    ui.painter().rect_filled(rect, 5.0, theme::HOVER);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 5.0, theme::SURFACE);
                }
                let col = if on || resp.hovered() {
                    theme::TEXT
                } else {
                    theme::MUTED
                };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    theme::medium(11.5),
                    col,
                );
                resp.on_hover_text(tip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            };
            ui.spacing_mut().item_spacing.x = 2.0;
            let ib = |ui: &mut egui::Ui, icon: Icon, tip: &str, on: bool| {
                icon_button(ui, icon, tip, on, true).clicked()
            };
            // A thin vertical rule between groups of buttons.
            let divider = |ui: &mut egui::Ui| {
                ui.add_space(6.0);
                let (rect, _) = ui.allocate_exact_size(vec2(1.0, 16.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, theme::TRACK);
                ui.add_space(6.0);
            };
            if ib(
                ui,
                Icon::Before,
                "Before: the photo without slider edits (B)",
                self.editor.before,
            ) {
                self.editor.before = !self.editor.before;
                self.editor.split = false;
                self.editor.preview.engine.dirty = true;
            }
            if ib(
                ui,
                Icon::Split,
                "Before | after side by side (Shift+B)",
                self.editor.split,
            ) {
                self.editor.split = !self.editor.split;
                self.editor.before = false;
                self.editor.preview.engine.dirty = true;
            }
            divider(ui);
            // Flags: a click sets, a second click clears (P / X / U).
            let flag = self.session.frames[i].sc.flag;
            for (f, icon, tip) in [
                (Flag::Pick, Icon::Flag, "Pick (P)"),
                (Flag::Reject, Icon::Reject, "Reject (X)"),
            ] {
                let on = flag == f;
                let tint = match f {
                    Flag::Pick => theme::OK,
                    _ => theme::ERR,
                };
                if icon_button_tinted(ui, icon, tip, on, true, on.then_some(tint)).clicked() {
                    self.dispatch(Action::FlagFrame {
                        index: i,
                        flag: if on { Flag::None } else { f },
                    });
                }
            }
            divider(ui);
            // Quarter turns, applied at once. Inside Crop & straighten they are pending.
            let cmd = egui::Modifiers::COMMAND;
            let key = |k| widgets::shortcut(ui.ctx(), cmd, k);
            let left = format!("Rotate left ({})", key(egui::Key::OpenBracket));
            let right = format!("Rotate right ({})", key(egui::Key::CloseBracket));
            if ib(ui, Icon::RotateLeft, &left, false) {
                self.dispatch(Action::RotateFrame {
                    index: i,
                    clockwise: false,
                });
                self.editor.preview.engine.dirty = true;
            }
            if ib(ui, Icon::RotateRight, &right, false) {
                self.dispatch(Action::RotateFrame {
                    index: i,
                    clockwise: true,
                });
                self.editor.preview.engine.dirty = true;
            }
            // Zoom presets in the same button style, right-aligned (laid out
            // right to left, so listed from the last).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let presets = [
                    (Preset::One, "100%", "Zoom to 100 %"),
                    (Preset::Fit, "Fit", "Fit the whole picture"),
                ];
                for (pr, label, tip) in presets {
                    if toggle(ui, label, preset == pr, tip) {
                        self.editor.zoom_req = Some(match pr {
                            Preset::Fit | Preset::Other => ZoomReq::Absolute(0.0),
                            Preset::One => ZoomReq::Absolute(full),
                        });
                    }
                }
                // The level itself, left of the presets so they stay put.
                if preset == Preset::Other
                    && let Some(z) = self.editor.zoom
                {
                    let level = format!("{:.0}%", z / full * 100.0);
                    toggle(ui, &level, true, "Current zoom");
                }
            });
        });
    }
}

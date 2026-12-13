//! The Crop & Straighten panel under the tool strip and its bar under the
//! canvas.

use eframe::egui::{self, vec2};

use super::Tool;
use super::*;
use crate::app::NlpApp;
use crate::app::widgets::{self, Icon, icon_button, theme};

impl NlpApp {
    /// Under the tool strip while cropping: Aspect and its lock, turns, level, Auto,
    /// Angle, Reset and Close.
    pub(crate) fn crop_panel(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(mut c) = self.editor.crop().copied() else {
            return;
        };
        let mut changed = false;
        let mut turn: Option<Option<bool>> = None;
        let (mut auto, mut reset, mut close) = (false, false, false);
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Crop & Straighten")
                        .color(theme::MUTED)
                        .size(12.0),
                );
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if widgets::combo_row(
                        ui,
                        "Aspect",
                        &mut c.aspect,
                        CropAspect::ALL,
                        CropAspect::label,
                        LOCK_W,
                    ) {
                        c.swapped = false;
                        changed = true;
                    }
                    let locked = c.aspect != CropAspect::Free;
                    let (icon, tip) = if locked {
                        (Icon::Lock, "Aspect locked: click to drag each edge freely")
                    } else {
                        (Icon::Unlock, "Aspect unlocked: click to keep a fixed shape")
                    };
                    if icon_button(ui, icon, tip, locked, true).clicked() {
                        if locked {
                            c.locked_aspect = c.aspect;
                            c.aspect = CropAspect::Free;
                        } else {
                            c.aspect = c.locked_aspect;
                        }
                        c.swapped = false;
                        changed = true;
                    }
                });
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(ui, Icon::RotateLeft, "Rotate left (Cmd+[)", false, true)
                            .clicked()
                        {
                            turn = Some(Some(false));
                        }
                        if icon_button(ui, Icon::RotateRight, "Rotate right (Cmd+])", false, true)
                            .clicked()
                        {
                            turn = Some(Some(true));
                        }
                        if icon_button(ui, Icon::Flip, "Flip horizontally", c.flip_h, true)
                            .clicked()
                        {
                            turn = Some(None);
                        }
                        if icon_button(
                            ui,
                            Icon::Level,
                            "Draw a line along something that should be level",
                            c.level.on(),
                            true,
                        )
                        .clicked()
                        {
                            c.level = if c.level.on() {
                                Level::Off
                            } else {
                                Level::Armed
                            };
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            auto = ui
                                .add(widgets::ghost("Auto"))
                                .on_hover_text("Find the frame inside the film rebate and holder")
                                .clicked();
                        });
                    },
                );
                let moved = widgets::Slider::new("Angle", &mut c.angle, -45.0..=45.0)
                    .decimals(1)
                    .tip("Straighten; or draw a line with the level tool")
                    .show(ui);
                c.straightening =
                    (c.straightening || moved) && ui.input(|inp| inp.pointer.any_down());
                changed |= moved;
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        close = ui
                            .add(widgets::ghost("Close"))
                            .on_hover_text("Apply the crop; Esc cancels it")
                            .clicked();
                        reset = ui
                            .add(widgets::ghost("Reset"))
                            .on_hover_text("Back to the whole frame, unstraightened")
                            .clicked();
                    },
                );
            });
        if reset {
            c.insets = [0.0; 4];
            c.angle = 0.0;
            changed = true;
        }
        self.editor.put_back(Tool::Crop(c), true);
        if changed {
            self.fit_pending_crop();
            self.editor.preview.engine.dirty = true;
        }
        if let Some(t) = turn {
            self.crop_transform(t);
        }
        if auto {
            self.detect_frame(i);
        }
        if close {
            self.apply_crop(i);
        }
    }

    /// The bar under the canvas while cropping: Tool Overlay and Done.
    pub(crate) fn crop_bar(&mut self, ui: &mut egui::Ui, i: usize) {
        let mut done = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                egui::RichText::new("Tool Overlay")
                    .color(theme::MUTED)
                    .size(12.0),
            );
            widgets::combo("crop_grid")
                .width(92.0)
                .selected_text(self.editor.crop_grid.label())
                .show_ui(ui, |ui| {
                    for o in CropGrid::ALL {
                        if ui
                            .selectable_label(self.editor.crop_grid == o, o.label())
                            .clicked()
                        {
                            self.editor.crop_grid = o;
                        }
                    }
                })
                .response
                .on_hover_text("When the rule-of-thirds grid shows");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui
                    .add(widgets::primary("Done"))
                    .on_hover_text("Enter")
                    .clicked();
            });
        });
        if done {
            self.apply_crop(i);
        }
    }
}

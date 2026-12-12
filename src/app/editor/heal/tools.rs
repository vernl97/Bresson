//! The Spot Edit panel and its bar: clone/heal mode, size, opacity, reset,
//! overlay and visualize-spots toggles.

use eframe::egui;

use super::Tool;
use super::*;
use crate::app::NlpApp;
use crate::app::widgets::{self, theme};
use crate::engine::settings::{HealMode, HealSpot, Settings};

impl NlpApp {
    pub(crate) fn toggle_heal(&mut self, i: usize) {
        if self.editor.heal().is_some() {
            self.editor.close_tool();
            return;
        }
        if self.editor.crop().is_some() {
            self.apply_crop(i);
        }
        // The tool works on the edited picture, side by side only gets in the way.
        if self.editor.before || self.editor.split {
            self.editor.before = false;
            self.editor.split = false;
            self.editor.preview.dirty = true;
        }
        self.editor.set_tool(Tool::Heal(HealEdit::default()));
    }

    /// `[` and `]`: the size of the selected spot, and of the next one.
    pub(crate) fn step_heal_size(&mut self, i: usize, larger: bool) {
        let Some(h) = self.editor.heal_mut() else {
            return;
        };
        let k = if larger { SIZE_STEP } else { 1.0 / SIZE_STEP };
        h.radius = (h.radius * k).clamp(MIN_RADIUS, MAX_RADIUS);
        let (radius, selected) = (h.radius, h.selected);
        if let Some(n) = selected {
            self.edit_spots(i, |spots| {
                if let Some(spot) = spots.get_mut(n) {
                    spot.radius = radius;
                }
            });
        }
    }

    /// Delete / Backspace, and the bar's button: remove the selected spot.
    pub(crate) fn delete_heal_spot(&mut self, i: usize) {
        let Some(h) = self.editor.heal_mut() else {
            return;
        };
        let Some(n) = h.selected.take() else {
            return;
        };
        self.edit_spots(i, |spots| {
            if n < spots.len() {
                spots.remove(n);
            }
        });
    }

    /// Under the tool strip while healing: Clone / Heal, Size, Opacity, Reset, Close.
    pub(crate) fn heal_panel(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        let Some(mut h) = self.editor.heal().cloned() else {
            return;
        };
        let (mut reset, mut close) = (false, false);
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Spot Edit")
                            .color(theme::MUTED)
                            .size(12.0),
                    );
                    ui.add_space(12.0);
                    h.pending |= widgets::segmented(
                        ui,
                        &mut h.mode,
                        &[(HealMode::Clone, "Clone"), (HealMode::Heal, "Heal")],
                    );
                });
                ui.add_space(4.0);
                let spot = HealSpot::default();
                let mut size = size_of(h.radius);
                if widgets::Slider::new("Size", &mut size, 1.0..=100.0)
                    .default(size_of(spot.radius))
                    .tip("Size of the selected spot, or of the next one ([ and ])")
                    .show(ui)
                {
                    h.radius = radius_of(size);
                    h.pending = true;
                }
                h.pending |= widgets::Slider::new("Opacity", &mut h.opacity, 0.0..=100.0)
                    .default(spot.opacity)
                    .tip("How much of the selected spot, or of the next one, shows")
                    .show(ui);
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 28.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        close = ui.add(widgets::ghost("Close")).clicked();
                        reset = ui
                        .add_enabled(!s.heal.is_empty(), widgets::ghost("Reset"))
                        .on_hover_text(
                            "Remove every spot from this frame; Delete removes the selected one",
                        )
                        .clicked();
                    },
                );
            });
        if h.pending && !ui.input(|inp| inp.pointer.any_down()) {
            h.pending = false;
            if let Some(spot) = h.selected.and_then(|n| s.heal.get_mut(n)) {
                (spot.radius, spot.opacity, spot.mode) = (h.radius, h.opacity, h.mode);
            }
        }
        if reset {
            s.heal.clear();
            h.selected = None;
            h.drag = None;
        }
        self.editor.put_back(Tool::Heal(h), !close);
    }

    /// The bar under the canvas while healing: Tool Overlay, Visualize Spots, Done.
    pub(crate) fn heal_bar(&mut self, ui: &mut egui::Ui) {
        let Some(mut h) = self.editor.heal().cloned() else {
            return;
        };
        let mut done = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                egui::RichText::new("Tool Overlay")
                    .color(theme::MUTED)
                    .size(12.0),
            );
            widgets::combo("heal_overlay")
                .width(92.0)
                .selected_text(h.overlay.label())
                .show_ui(ui, |ui| {
                    for o in ToolOverlay::ALL {
                        if ui.selectable_label(h.overlay == o, o.label()).clicked() {
                            h.overlay = o;
                        }
                    }
                });
            ui.add_space(14.0);
            widgets::checkbox(ui, &mut h.visualize, "Visualize Spots").on_hover_text(
                "Show the picture as black and white detail, so that dust stands out",
            );
            ui.add_enabled_ui(h.visualize, |ui| {
                widgets::mini_slider(ui, &mut h.level, 0.0..=1.0, 150.0)
                    .on_hover_text("Sensitivity");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui
                    .add(widgets::primary("Done"))
                    .on_hover_text("Enter")
                    .clicked();
            });
        });
        self.editor.put_back(Tool::Heal(h), !done);
    }
}

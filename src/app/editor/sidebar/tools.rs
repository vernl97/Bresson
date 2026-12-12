//! The editor's tool strip: the buttons that pick the canvas tool.

use eframe::egui::{self, vec2};

use crate::app::NlpApp;
use crate::app::widgets::{self, Icon, theme};

impl NlpApp {
    /// The tool strip under the histogram: Crop, Heal, Dodge & burn.
    pub(crate) fn tool_strip(&mut self, ui: &mut egui::Ui, i: usize) {
        // The tools sit in one inset tray, like the segmented controls.
        egui::Frame::new()
            .fill(theme::BG)
            .corner_radius(theme::RADIUS as f32 + 1.0)
            .inner_margin(2.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let n = 3.0;
                    let size = vec2((ui.available_width() - 2.0 * (n - 1.0)) / n, 32.0);
                    let cropping = self.editor.crop().is_some();
                    if widgets::sized_icon_button(
                        ui,
                        Icon::Crop,
                        "Crop & straighten (C)",
                        cropping,
                        true,
                        None,
                        size,
                        3.0,
                    )
                    .clicked()
                    {
                        if cropping {
                            self.apply_crop(i);
                        } else {
                            self.enter_crop(i);
                        }
                    }
                    let healing = self.editor.heal().is_some();
                    if widgets::sized_icon_button(
                        ui,
                        Icon::Heal,
                        "Spot healing: remove dust and scratches (Q)",
                        healing,
                        true,
                        None,
                        size,
                        3.0,
                    )
                    .clicked()
                    {
                        self.toggle_heal(i);
                    }
                    let burning = self.editor.burn().is_some();
                    if widgets::sized_icon_button(
                        ui,
                        Icon::Burn,
                        "Dodge & burn: lighten or darken areas by hand (K)",
                        burning,
                        true,
                        None,
                        size,
                        3.0,
                    )
                    .clicked()
                    {
                        self.toggle_burn(i);
                    }
                });
            });
        ui.add_space(2.0);
    }
}

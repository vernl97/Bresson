//! Format, colour space and sharpening fields, plus the footer buttons.

use eframe::egui;

use crate::app::widgets;
use crate::engine::settings::{ExportFormat, ExportSettings, OutputSpace, Sharpening};

pub(super) fn export_format_fields(ui: &mut egui::Ui, ex: &mut ExportSettings) -> bool {
    let mut save = false;
    widgets::form(ui, |ui| {
        save |= widgets::fl_combo(
            ui,
            "Format",
            &mut ex.format,
            ExportFormat::ALL,
            ExportFormat::label,
            "",
        );
        save |= widgets::fl_combo(
            ui,
            "Colour space",
            &mut ex.space,
            OutputSpace::ALL,
            OutputSpace::label,
            "",
        );

        if ex.format == ExportFormat::Jpeg {
            ui.add_space(6.0);
            save |= widgets::Slider::u8("Quality", &mut ex.jpeg_quality, 1..=100)
                .default(95)
                .origin(0.0)
                .tip("JPEG compression quality (1-100)")
                .show(ui);
            ui.add_space(6.0);
            save |= widgets::checkbox(ui, &mut ex.hdr, "HDR (gain map)")
                .on_hover_text(
                    "Up to two stops of extra highlight on HDR screens; \
                     other viewers show the standard image",
                )
                .changed();
        }

        ui.add_space(6.0);
        save |= widgets::fl_combo(
            ui,
            "Sharpening",
            &mut ex.sharpening,
            Sharpening::ALL,
            Sharpening::label,
            "Applied to the exported file only. Leave As Set uses the frame's own setting.",
        );
    });
    save
}

pub(super) fn export_footer_buttons(ui: &mut egui::Ui) -> (bool, bool) {
    let mut go = false;
    let mut cancel = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .add(widgets::primary("Export").min_size(egui::vec2(96.0, 30.0)))
            .clicked()
            || (!ui.ctx().egui_wants_keyboard_input()
                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            go = true;
        }
        if ui
            .add(widgets::ghost("Cancel").min_size(egui::vec2(80.0, 30.0)))
            .clicked()
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            cancel = true;
        }
    });
    (go, cancel)
}

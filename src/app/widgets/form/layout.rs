//! The label column dialog forms lay their rows out in, and the rows.

use eframe::egui::{self, Sense, Ui};

use super::super::slider::TRACK_GAP;
use super::super::theme;
use super::form_label_w;

/// Width of the label column in dialog forms (see [`form`]).
pub const FORM_LABEL_W: f32 = 118.0;

/// Lay out `add` as a form: every dropdown and slider puts its label in one
/// left-aligned column and its control in the next, so a dialog reads as one
/// grid instead of stacked labels beside inline sliders.
pub fn form<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    form_with(ui, FORM_LABEL_W, add)
}

/// [`form`] with a label column `w` wide, for forms of short labels.
pub fn form_with<R>(ui: &mut Ui, w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = egui::Id::new("form_label_w");
    ui.data_mut(|d| d.insert_temp(id, w));
    let r = add(ui);
    ui.data_mut(|d| d.remove::<f32>(id));
    r
}

/// The label column of a form row: allocates it at the row's cursor and
/// writes `label` in it, so the control that follows starts at the column's end.
pub fn form_label(ui: &mut Ui, label: &str, tip: &str) {
    let w = form_label_w(ui).unwrap_or(FORM_LABEL_W);
    let (col, _) = ui.allocate_exact_size(egui::vec2(w + TRACK_GAP, 28.0), Sense::hover());
    // A child ui, so the row's cursor stays at the end of the column.
    let mut label_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(col)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let l = label_ui.label(egui::RichText::new(label).color(theme::MUTED));
    if !tip.is_empty() {
        l.on_hover_text(tip);
    }
}

/// A single-line text field in a form row: label column, then the field.
pub fn form_text(ui: &mut Ui, label: &str, v: &mut String, hint: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        form_label(ui, label, "");
        ui.add(
            egui::TextEdit::singleline(v)
                .hint_text(hint)
                .desired_width(ui.available_width() - 4.0),
        )
        .changed()
    })
    .inner
}

/// A form group's title: quiet, medium weight, with room above.
pub fn form_heading(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(title)
            .font(theme::medium(12.0))
            .color(theme::TEXT),
    );
    ui.add_space(2.0);
}

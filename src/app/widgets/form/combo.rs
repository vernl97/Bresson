//! Dropdowns: the app's combo, the labelled one, the film stock field, and
//! the one laid out in a slider's columns.

use eframe::egui::{self, Sense, Ui};

use super::super::slider::{LABEL_W, TRACK_GAP};
use super::super::{chevron, theme};
use super::form_label_w;
use super::layout::form_label;

/// The app's dropdown: a filled box with the sections' thin chevron.
pub fn combo(id: impl std::hash::Hash + std::fmt::Debug) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id).icon(|ui, rect, visuals, _open| {
        chevron(ui.painter(), rect.center(), true, visuals.fg_stroke.color);
    })
}

/// Dropdown with its label: above it, full width, in the sidebar; in a
/// [`form`](super::form), in the label column with the box beside it.
pub fn fl_combo<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    v: &mut T,
    all: &[T],
    name: impl Fn(T) -> &'static str,
    tip: &str,
) -> bool {
    let mut changed = false;
    let in_form = form_label_w(ui);
    let mut show = |ui: &mut Ui| {
        combo(("fl_combo", label, std::any::type_name::<T>(), ui.id()))
            .width((ui.available_width() - 4.0).max(60.0))
            .height(400.0)
            .selected_text(name(*v))
            .show_ui(ui, |ui| {
                for &o in all {
                    if ui.selectable_label(*v == o, name(o)).clicked() && *v != o {
                        *v = o;
                        changed = true;
                    }
                }
            });
    };
    if in_form.is_some() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            form_label(ui, label, tip);
            show(ui);
        });
        return changed;
    }
    if !label.is_empty() {
        let l = ui.label(egui::RichText::new(label).small().color(theme::MUTED));
        if !tip.is_empty() {
            l.on_hover_text(tip);
        }
    }
    show(ui);
    ui.add_space(4.0);
    changed
}

/// A film stock field: free text with a dropdown of the bundled films
/// (the crosstalk folder). Typing filters the list; any text is allowed.
pub fn stock_combo(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let mut changed = false;
    let pad = ui.spacing().button_padding;
    let edit = ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            // Keep typed text clear of the chevron drawn inside the field.
            .margin(egui::Margin {
                left: pad.x as i8,
                right: 22,
                top: pad.y as i8,
                bottom: pad.y as i8,
            })
            .desired_width((width - 8.0).max(40.0)),
    );
    changed |= edit.changed();
    let arrow_rect = egui::Rect::from_min_max(
        edit.rect.right_top() - egui::vec2(22.0, 0.0),
        edit.rect.right_bottom(),
    );
    let arrow = ui
        .interact(arrow_rect, ui.id().with("stock_arrow"), Sense::click())
        .on_hover_text("Choose a film stock");
    let col = if arrow.hovered() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    chevron(ui.painter(), arrow.rect.center(), true, col);
    let names = crate::engine::presets::film_stock_names();
    let q = value.trim().to_lowercase();
    let typed = !q.is_empty() && !names.iter().any(|n| n.to_lowercase() == q);
    egui::Popup::menu(&arrow).show(|ui| {
        ui.set_min_width(220.0);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for n in names
                    .iter()
                    .filter(|n| !typed || n.to_lowercase().contains(&q))
                {
                    if ui.selectable_label(*value == *n, n).clicked() {
                        *value = n.clone();
                        changed = true;
                    }
                }
            });
    });
    let mut r = edit;
    if changed {
        r.mark_changed();
    }
    r
}

/// A dropdown in a slider's columns: the label right-aligned in the label
/// column, the box from the track to `trailing` short of the row's end.
pub fn combo_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    v: &mut T,
    all: &[T],
    name: impl Fn(T) -> &'static str,
    trailing: f32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL_W, 26.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| ui.label(egui::RichText::new(label).color(theme::MUTED)),
        );
        ui.add_space(TRACK_GAP);
        combo(("combo_row", label, std::any::type_name::<T>()))
            .width((ui.available_width() - trailing).max(60.0))
            .height(400.0)
            .selected_text(name(*v))
            .show_ui(ui, |ui| {
                for &o in all {
                    if ui.selectable_label(*v == o, name(o)).clicked() && *v != o {
                        *v = o;
                        changed = true;
                    }
                }
            });
    });
    changed
}

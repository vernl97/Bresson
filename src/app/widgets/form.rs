//! Form layout, dropdowns, checkboxes, and collapsible sections.

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui};

use super::slider::{LABEL_W, TRACK_GAP};
use super::{bleed, chevron, theme};

const ACCENT_HOVER: Color32 = Color32::WHITE;

/// The app's dropdown: a filled box with the sections' thin chevron.
pub fn combo(id: impl std::hash::Hash + std::fmt::Debug) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id).icon(|ui, rect, visuals, _open| {
        chevron(ui.painter(), rect.center(), true, visuals.fg_stroke.color);
    })
}

/// Width of the label column in dialog forms (see [`form`]).
pub const FORM_LABEL_W: f32 = 118.0;

pub(super) fn form_label_w(ui: &Ui) -> Option<f32> {
    ui.data(|d| d.get_temp::<f32>(egui::Id::new("form_label_w")))
}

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

/// A collapsible group at the foot of a form: a chevron and a title that
/// open on click; remembered per title. Returns whether it is open.
pub fn form_disclosure(ui: &mut Ui, title: &str, default_open: bool) -> bool {
    let id = ui.make_persistent_id(("disclosure", title));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, default_open));
    ui.add_space(8.0);
    let g = ui
        .painter()
        .layout_no_wrap(title.to_string(), theme::medium(12.0), theme::TEXT);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 22.0, 22.0), Sense::click());
    let col = if resp.hovered() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    chevron(
        ui.painter(),
        egui::pos2(rect.left() + 5.0, rect.center().y),
        open,
        col,
    );
    ui.painter().galley_with_override_text_color(
        egui::pos2(rect.left() + 16.0, rect.center().y - g.size().y / 2.0),
        g,
        col,
    );
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    open
}

/// Dropdown with its label: above it, full width, in the sidebar; in a
/// [`form`], in the label column with the box beside it.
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

/// Checkbox in the app's style: an outlined box that fills with the accent
/// colour when checked (egui's own box is nearly invisible on the panels).
pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(13.0), theme::TEXT);
    let size = egui::vec2(14.0 + 8.0 + g.size().x, ui.spacing().interact_size.y);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    let on = *checked;
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, text));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let b = Rect::from_center_size(
            egui::pos2(rect.left() + 7.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        );
        let hot = resp.hovered();
        if on {
            p.rect_filled(b, 3.5, if hot { ACCENT_HOVER } else { theme::ACCENT });
            p.add(egui::Shape::line(
                vec![
                    b.center() + egui::vec2(-3.5, 0.2),
                    b.center() + egui::vec2(-1.0, 2.8),
                    b.center() + egui::vec2(3.6, -2.6),
                ],
                egui::Stroke::new(1.8, theme::ON_ACCENT),
            ));
        } else {
            p.rect(
                b,
                3.5,
                theme::SURFACE,
                egui::Stroke::new(1.2, if hot { theme::MUTED } else { theme::FAINT }),
                egui::StrokeKind::Inside,
            );
        }
        let col = if enabled { theme::TEXT } else { theme::FAINT };
        p.galley_with_override_text_color(
            egui::pos2(b.right() + 8.0, rect.center().y - g.size().y / 2.0),
            g,
            col,
        );
    }
    resp
}

/// The next section header follows flush, with no open-section spacing.
pub fn reset_section_gap(ui: &mut Ui) {
    ui.data_mut(|d| d.insert_temp(egui::Id::new("section_prev_open"), false));
}

/// Fades the bottom of `rect` into the panel, to show that it scrolls on.
pub fn scroll_fade(ui: &Ui, rect: Rect) {
    const H: f32 = 28.0;
    let r = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - H), rect.max);
    let mut mesh = egui::Mesh::default();
    for (pos, col) in [
        (r.left_top(), Color32::TRANSPARENT),
        (r.right_top(), Color32::TRANSPARENT),
        (r.right_bottom(), theme::PANEL),
        (r.left_bottom(), theme::PANEL),
    ] {
        mesh.colored_vertex(pos, col);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// A sidebar section header. When `modified`, a dot after the title marks
/// the edit and hovering the header offers Reset; returns (open, reset).
pub fn fold_section(ui: &mut Ui, title: &str, default_open: bool, modified: bool) -> (bool, bool) {
    let id = ui.make_persistent_id(("fold", title));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, default_open));
    // Flat bands that run edge to edge, like Lightroom's panel headers. A
    // little room after an open body; closed headers stack flush.
    let prev_open: bool = ui
        .data(|d| d.get_temp(egui::Id::new("section_prev_open")))
        .unwrap_or(false);
    ui.data_mut(|d| d.insert_temp(egui::Id::new("section_prev_open"), open));
    ui.add_space(if prev_open { 8.0 } else { 0.0 });
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
    // Cancel the row spacing egui adds after a widget, so closed headers touch.
    ui.add_space(-ui.spacing().item_spacing.y);
    let hot = resp.hovered();
    let p = ui.painter();
    let band = bleed(rect);
    p.with_clip_rect(band.expand2(egui::vec2(0.0, 2.0)))
        .rect_filled(
            band,
            0.0,
            if hot {
                Color32::from_rgb(33, 33, 36)
            } else {
                theme::BG
            },
        );
    // A fine rule along the bottom edge keeps stacked headers apart.
    p.with_clip_rect(band.expand2(egui::vec2(0.0, 2.0))).hline(
        band.x_range(),
        band.bottom() - 0.5,
        egui::Stroke::new(1.0, Color32::from_rgb(46, 46, 50)),
    );
    let title_rect = p.text(
        rect.right_center() - egui::vec2(18.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        title,
        theme::medium(13.5),
        theme::TEXT,
    );
    if modified {
        p.circle_filled(
            egui::pos2(title_rect.left() - 9.0, rect.center().y),
            2.5,
            theme::ACCENT,
        );
    }
    // Reset sits at the left end while the header is hovered.
    let mut reset_rect = None;
    if modified && hot {
        let g = p.layout_no_wrap("Reset".into(), FontId::proportional(11.0), theme::MUTED);
        let r = Rect::from_min_size(
            egui::pos2(rect.left() + 12.0, rect.center().y - g.size().y / 2.0),
            g.size(),
        );
        let over = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|q| r.expand(4.0).contains(q));
        p.galley_with_override_text_color(
            r.min,
            g,
            if over { theme::ACCENT } else { theme::MUTED },
        );
        reset_rect = Some(r.expand(4.0));
    }
    chevron(
        p,
        egui::pos2(rect.right() - 4.0, rect.center().y),
        open,
        if hot { theme::TEXT } else { theme::MUTED },
    );
    let mut reset = false;
    if resp.clicked() {
        let on_reset = reset_rect
            .zip(resp.interact_pointer_pos())
            .is_some_and(|(r, q)| r.contains(q));
        if on_reset {
            reset = true;
        } else {
            open = !open;
            ui.data_mut(|d| d.insert_persisted(id, open));
        }
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if modified {
            resp.on_hover_text(format!("{title} has been edited"));
        }
    }
    if open {
        ui.add_space(4.0);
    }
    (open, reset)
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

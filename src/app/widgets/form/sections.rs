//! Sidebar sections: the collapsible headers, the disclosure at the foot of a
//! form, and the scroll fade.

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui};

use super::super::{bleed, chevron, theme};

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
        .rect_filled(band, 0.0, if hot { theme::PANEL } else { theme::BG });
    // A fine rule along the bottom edge keeps stacked headers apart.
    p.with_clip_rect(band.expand2(egui::vec2(0.0, 2.0))).hline(
        band.x_range(),
        band.bottom() - 0.5,
        egui::Stroke::new(1.0, theme::SURFACE),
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
            p.rect_filled(
                b,
                3.5,
                if hot {
                    theme::ACCENT_HOVER
                } else {
                    theme::ACCENT
                },
            );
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

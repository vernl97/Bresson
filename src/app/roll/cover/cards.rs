//! One roll's card on the Projects list: painting, actions, context menu.

use std::path::Path;

use eframe::egui::{self, Sense, vec2};

use super::super::widgets::{self, Icon, theme};
use super::super::{CARD_PAD, META_H, NAME_H, TEXT_GAP};
use super::{cover_uv, mosaic};
use crate::session::{COVER_FRAMES, RollSummary, roll_name, row_meta};

pub(in crate::app::roll) enum RowAction {
    Open,
    Details,
    Remove,
    Locate,
}

fn truncated(
    ui: &egui::Ui,
    text: String,
    font: egui::FontId,
    color: egui::Color32,
    max_w: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(1.0));
    ui.fonts_mut(|f| f.layout_job(job))
}

/// A card's picture: the roll's frames, or what stands in for them.
fn paint_picture(
    ui: &egui::Ui,
    rect: egui::Rect,
    summary: Option<&RollSummary>,
    frames: &[egui::TextureHandle],
) {
    if frames.is_empty() {
        let count = summary
            .filter(|c| c.loaded)
            .map_or(COVER_FRAMES, |c| c.count);
        for r in mosaic(rect, count.clamp(1, COVER_FRAMES)) {
            ui.painter().rect_filled(r, 2.0, theme::BG);
        }
        return;
    }
    for (t, r) in frames.iter().zip(mosaic(rect, frames.len())) {
        ui.painter().image(
            t.id(),
            r,
            cover_uv(t.size(), r.size()),
            egui::Color32::WHITE,
        );
    }
}

/// One roll: the whole card opens it. Returns the action and whether the card
/// is on screen. It lays itself out in `rect` and allocates nothing, so the
/// hover-only button can't move its neighbours.
pub(in crate::app::roll) fn roll_card(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    dir: &Path,
    summary: Option<&RollSummary>,
    frames: &[egui::TextureHandle],
) -> (Option<RowAction>, bool) {
    if !ui.is_rect_visible(rect) {
        return (None, false);
    }
    let resp = ui.interact(rect, ui.id().with(("roll_card", dir)), Sense::click());
    let mut action = None;
    let exists = summary.is_none_or(|c| c.exists);
    let path = dir.display().to_string();
    let hovered = ui.rect_contains_pointer(rect);
    ui.painter().rect(
        rect,
        10.0,
        if hovered && exists {
            theme::SURFACE
        } else {
            theme::PANEL
        },
        egui::Stroke::new(1.0, theme::LINE),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(CARD_PAD);
    let picture = egui::Rect::from_min_max(
        inner.min,
        egui::pos2(inner.right(), inner.bottom() - TEXT_GAP - NAME_H - META_H),
    );
    paint_picture(ui, picture, summary, frames);

    // In the picture's place: why there are no frames.
    let empty = summary.is_some_and(|c| c.loaded && c.exists && c.count == 0);
    if !exists || empty {
        action = action.or(paint_card_empty_state(ui, picture, exists));
    }

    action = action.or(paint_card_footer(
        ui,
        inner,
        picture.bottom(),
        dir,
        summary,
        hovered,
    ));

    if resp.hovered() && exists {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() && exists {
        action = Some(RowAction::Open);
    }
    resp.clone().on_hover_text(widgets::short_path(&path));
    if let Some(menu_act) = card_context_menu(resp, exists) {
        action = Some(menu_act);
    }
    (action, true)
}

fn paint_card_empty_state(
    ui: &mut egui::Ui,
    picture: egui::Rect,
    exists: bool,
) -> Option<RowAction> {
    let (text, color) = if exists {
        ("No frames yet", theme::MUTED)
    } else {
        ("Folder not found", theme::WARN)
    };
    let centre = picture.center() - vec2(0.0, if exists { 0.0 } else { 16.0 });
    ui.painter().text(
        centre,
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(12.0),
        color,
    );
    if !exists {
        let r = egui::Rect::from_center_size(picture.center() + vec2(0.0, 14.0), vec2(90.0, 30.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        ));
        if child
            .add(widgets::ghost("Locate…"))
            .on_hover_text("Find the folder this roll moved to")
            .clicked()
        {
            return Some(RowAction::Locate);
        }
    }
    None
}

fn paint_card_footer(
    ui: &mut egui::Ui,
    inner: egui::Rect,
    picture_bottom: f32,
    dir: &Path,
    summary: Option<&RollSummary>,
    hovered: bool,
) -> Option<RowAction> {
    let mut action = None;
    let exists = summary.is_none_or(|c| c.exists);
    let info = summary.and_then(|c| c.info.as_ref());
    let small = egui::FontId::proportional(12.0);
    // Under the picture: the name and details, with the remove icon on hover.
    let name_y = picture_bottom + TEXT_GAP;
    let meta_y = name_y + NAME_H;
    let close = egui::Rect::from_center_size(
        egui::pos2(inner.right() - 13.0, (name_y + inner.bottom()) / 2.0),
        vec2(26.0, 26.0),
    );
    let text_w = close.left() - 8.0 - inner.left();
    let title = truncated(
        ui,
        roll_name(dir, info),
        theme::medium(14.0),
        if exists { theme::TEXT } else { theme::FAINT },
        text_w,
    );
    ui.painter()
        .galley(egui::pos2(inner.left(), name_y), title, theme::TEXT);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if !exists {
        let g = truncated(
            ui,
            widgets::short_path(&dir.display().to_string()),
            small,
            theme::FAINT,
            text_w,
        );
        ui.painter()
            .galley(egui::pos2(inner.left(), meta_y), g, theme::FAINT);
    } else if let Some(c) = summary.filter(|c| c.loaded) {
        let no_stock = info.is_none_or(|i| i.metadata.film_stock.is_empty());
        let link = no_stock.then(|| {
            ui.painter()
                .layout_no_wrap("Add film details".into(), small.clone(), theme::ACCENT)
        });
        let link_w = link.as_ref().map_or(0.0, |l| l.size().x + 12.0);
        let g = truncated(ui, row_meta(c, now), small, theme::MUTED, text_w - link_w);
        let end = inner.left() + g.size().x;
        ui.painter()
            .galley(egui::pos2(inner.left(), meta_y), g, theme::MUTED);
        // Only while the card is hovered, like the grid's flag buttons: it
        // shouldn't compete with the pictures on every card.
        if let Some(l) = link.filter(|_| hovered) {
            let r = egui::Rect::from_min_size(egui::pos2(end + 12.0, meta_y), l.size());
            let id = ui.id().with(("film_details", dir));
            let lr = ui.interact(r, id, Sense::click());
            ui.painter().galley(r.min, l, theme::ACCENT);
            if lr.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().hline(
                    r.x_range(),
                    r.bottom(),
                    egui::Stroke::new(1.0, theme::ACCENT),
                );
            }
            if lr.clicked() {
                action = Some(RowAction::Details);
            }
        }
    }
    if hovered {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(close));
        if widgets::icon_button(
            &mut child,
            Icon::Close,
            "Remove from this list (no files are deleted)",
            false,
            true,
        )
        .clicked()
        {
            action = Some(RowAction::Remove);
        }
    }
    action
}

fn card_context_menu(resp: egui::Response, exists: bool) -> Option<RowAction> {
    let mut action = None;
    resp.context_menu(|ui| {
        if exists {
            if ui.button("Open").clicked() {
                action = Some(RowAction::Open);
            }
            if ui.button("Roll info…").clicked() {
                action = Some(RowAction::Details);
            }
        } else if ui.button("Locate…").clicked() {
            action = Some(RowAction::Locate);
        }
        ui.separator();
        if ui.button("Remove from list").clicked() {
            action = Some(RowAction::Remove);
        }
    });
    action
}

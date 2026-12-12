//! Bare toolbar slider: track and knob, no label or value.

use std::ops::RangeInclusive;

use eframe::egui::{self, Rect, Sense, Ui};

use crate::app::widgets::theme;

/// Bare slim slider (track and knob, no label or value) for toolbars,
/// drawn like [`Slider`](super::Slider).
pub fn mini_slider(
    ui: &mut Ui,
    v: &mut f32,
    range: RangeInclusive<f32>,
    width: f32,
) -> egui::Response {
    let (lo, hi) = (*range.start(), *range.end());
    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(width, 18.0), Sense::click_and_drag());
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, rect.center().y - 1.0),
        egui::pos2(rect.right() - 6.0, rect.center().y + 1.0),
    );
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let nv = lo + t * (hi - lo);
        if (nv - *v).abs() > 1e-3 {
            *v = nv;
            resp.mark_changed();
        }
    }
    let hot = resp.hovered() || resp.dragged();
    let p = ui.painter();
    let x = track.left() + track.width() * ((*v - lo) / (hi - lo)).clamp(0.0, 1.0);
    p.rect_filled(track, 1.0, theme::SLIDER_TRACK);
    p.rect_filled(
        Rect::from_min_max(track.left_top(), egui::pos2(x, track.bottom())),
        1.0,
        theme::MUTED,
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.circle(
        egui::pos2(x, track.center().y),
        if hot { 6.0 } else { 5.0 },
        theme::TEXT,
        egui::Stroke::new(2.0, theme::BG),
    );
    resp
}

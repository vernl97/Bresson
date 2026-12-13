//! The pending crop on the canvas: the overlay, its grid and the drags on
//! its edges, corners and the level line.

use eframe::egui::{self, Color32, Rect, Stroke, pos2, vec2};

use super::Tool;
use super::*;
use crate::app::NlpApp;
use crate::app::widgets::{pill, theme};

impl NlpApp {
    pub(crate) fn crop_overlay(
        &mut self,
        ui: &mut egui::Ui,
        resp: &egui::Response,
        img: Rect,
        avail: Rect,
    ) {
        let Some(mut c) = self.editor.crop().copied() else {
            return;
        };
        let r = insets_to_px(img, c.insets);

        if c.level.on() {
            if handle_level_drag(ui, resp, &mut c) {
                self.editor.preview.engine.dirty = true;
            }
        } else {
            if resp.drag_started() {
                c.drag = resp.interact_pointer_pos().and_then(|pos| crop_hit(r, pos));
            }
            if let (true, Some(h)) = (resp.dragged(), c.drag) {
                handle_crop_drag(resp.drag_delta(), img, &mut c, h);
            }
            if resp.drag_stopped() {
                c.drag = None;
            }
            if let Some(pos) = resp.hover_pos() {
                let icon = match c.drag.or_else(|| crop_hit(r, pos)) {
                    Some(Handle::L | Handle::R) => egui::CursorIcon::ResizeHorizontal,
                    Some(Handle::T | Handle::B) => egui::CursorIcon::ResizeVertical,
                    Some(Handle::TL | Handle::BR) => egui::CursorIcon::ResizeNwSe,
                    Some(Handle::TR | Handle::BL) => egui::CursorIcon::ResizeNeSw,
                    Some(Handle::Move) => egui::CursorIcon::Move,
                    None => egui::CursorIcon::Default,
                };
                ui.ctx().set_cursor_icon(icon);
            }
        }

        let angle_changed = self
            .editor
            .crop()
            .map(|o| o.angle != c.angle)
            .unwrap_or(false);
        self.editor.put_back(Tool::Crop(c), true);
        if angle_changed {
            self.editor.preview.engine.dirty = true;
        }

        paint_crop_overlay(ui, img, avail, &c, self.editor.crop_grid);
    }
}

fn insets_to_px(img: Rect, ins: [f32; 4]) -> Rect {
    Rect::from_min_max(
        pos2(
            img.left() + img.width() * ins[0] / 100.0,
            img.top() + img.height() * ins[1] / 100.0,
        ),
        pos2(
            img.right() - img.width() * ins[2] / 100.0,
            img.bottom() - img.height() * ins[3] / 100.0,
        ),
    )
}

fn crop_hit(r: Rect, pos: egui::Pos2) -> Option<Handle> {
    let near = |a: f32, b: f32| (a - b).abs() < 12.0;
    let (l, rr, t, b) = (
        near(pos.x, r.left()),
        near(pos.x, r.right()),
        near(pos.y, r.top()),
        near(pos.y, r.bottom()),
    );
    let inx = pos.x > r.left() - 12.0 && pos.x < r.right() + 12.0;
    let iny = pos.y > r.top() - 12.0 && pos.y < r.bottom() + 12.0;
    Some(match () {
        _ if l && t => Handle::TL,
        _ if rr && t => Handle::TR,
        _ if l && b => Handle::BL,
        _ if rr && b => Handle::BR,
        _ if l && iny => Handle::L,
        _ if rr && iny => Handle::R,
        _ if t && inx => Handle::T,
        _ if b && inx => Handle::B,
        _ if r.contains(pos) => Handle::Move,
        _ => return None,
    })
}

fn handle_level_drag(ui: &egui::Ui, resp: &egui::Response, c: &mut CropEdit) -> bool {
    let mut dirty = false;
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.drag_started() {
            c.level = Level::Drawing([[pos.x, pos.y], [pos.x, pos.y]]);
        } else if resp.dragged()
            && let Level::Drawing(line) = &mut c.level
        {
            line[1] = [pos.x, pos.y];
        }
    }
    if resp.drag_stopped() {
        if let Level::Drawing([a, b]) = c.level {
            let d = [b[0] - a[0], b[1] - a[1]];
            if (d[0] * d[0] + d[1] * d[1]).sqrt() > 24.0 {
                // Tilt from the nearest axis, so a vertical edge levels as well.
                let mut tilt = d[1].atan2(d[0]).to_degrees();
                tilt -= (tilt / 90.0).round() * 90.0;
                // Content turns clockwise with a positive angle, so undo the tilt.
                c.angle = ((c.angle - tilt).clamp(-45.0, 45.0) * 10.0).round() / 10.0;
                dirty = true;
            }
        }
        c.level = Level::Off;
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    dirty
}

fn handle_crop_drag(d: egui::Vec2, img: Rect, c: &mut CropEdit, h: Handle) {
    let (dx, dy) = (d.x / img.width() * 100.0, d.y / img.height() * 100.0);
    let ins = &mut c.insets;
    let (l, t, rr, b) = (ins[0], ins[1], ins[2], ins[3]);
    let k = c
        .aspect
        .ratio(img.width() / img.height())
        .map(|r| r / (img.width() / img.height()));
    match h {
        Handle::Move => {
            let mx = dx.clamp(-l, rr);
            let my = dy.clamp(-t, b);
            *ins = [l + mx, t + my, rr - mx, b - my];
        }
        _ => {
            if matches!(h, Handle::L | Handle::TL | Handle::BL) {
                ins[0] = (l + dx).clamp(0.0, 95.0 - rr);
            }
            if matches!(h, Handle::R | Handle::TR | Handle::BR) {
                ins[2] = (rr - dx).clamp(0.0, 95.0 - l);
            }
            if matches!(h, Handle::T | Handle::TL | Handle::TR) {
                ins[1] = (t + dy).clamp(0.0, 95.0 - b);
            }
            if matches!(h, Handle::B | Handle::BL | Handle::BR) {
                ins[3] = (b - dy).clamp(0.0, 95.0 - t);
            }
            if let Some(k) = k {
                lock_aspect(ins, h, k);
            }
        }
    }
}

fn paint_crop_overlay(ui: &egui::Ui, img: Rect, avail: Rect, c: &CropEdit, crop_grid: CropGrid) {
    let r = insets_to_px(img, c.insets);
    let p = ui.painter_at(avail);
    // Dark enough that a bright holder or scanner bed outside the crop ends
    // up near the canvas tone, not as a light surround to the print.
    let shade = Color32::from_black_alpha(205);
    p.rect_filled(
        Rect::from_min_max(img.min, pos2(img.right(), r.top())),
        0.0,
        shade,
    );
    p.rect_filled(
        Rect::from_min_max(pos2(img.left(), r.bottom()), img.max),
        0.0,
        shade,
    );
    p.rect_filled(
        Rect::from_min_max(pos2(img.left(), r.top()), pos2(r.left(), r.bottom())),
        0.0,
        shade,
    );
    p.rect_filled(
        Rect::from_min_max(pos2(r.right(), r.top()), pos2(img.right(), r.bottom())),
        0.0,
        shade,
    );
    // Dark under light, so the frame and handles read on a pale picture too.
    let ink = Color32::from_black_alpha(170);
    p.rect_stroke(r, 0.0, Stroke::new(3.5, ink), egui::StrokeKind::Middle);
    p.rect_stroke(
        r,
        0.0,
        Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Middle,
    );
    let changing = c.drag.is_some() || c.straightening;
    let grid = match crop_grid {
        CropGrid::Always => true,
        CropGrid::Auto => changing,
        CropGrid::Never => false,
    };
    if grid {
        let back = Stroke::new(2.0, Color32::from_black_alpha(90));
        let thirds = Stroke::new(0.8, Color32::from_white_alpha(150));
        for k in 1..3 {
            let fx = r.left() + r.width() * k as f32 / 3.0;
            let fy = r.top() + r.height() * k as f32 / 3.0;
            for st in [back, thirds] {
                p.line_segment([pos2(fx, r.top()), pos2(fx, r.bottom())], st);
                p.line_segment([pos2(r.left(), fy), pos2(r.right(), fy)], st);
            }
        }
    }
    let len = 22.0f32.min(r.width() / 3.0).min(r.height() / 3.0);
    for (corner, sx, sy) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.left_bottom(), 1.0, -1.0),
        (r.right_bottom(), -1.0, -1.0),
    ] {
        for hs in [Stroke::new(5.5, ink), Stroke::new(3.0, theme::TEXT)] {
            p.line_segment([corner, corner + vec2(len * sx, 0.0)], hs);
            p.line_segment([corner, corner + vec2(0.0, len * sy)], hs);
        }
    }
    // The level line being drawn.
    if let Level::Drawing([a, b]) = c.level {
        let (a, b) = (pos2(a[0], a[1]), pos2(b[0], b[1]));
        p.line_segment([a, b], Stroke::new(3.5, ink));
        p.line_segment([a, b], Stroke::new(1.5, theme::ACCENT));
        for e in [a, b] {
            p.circle(e, 4.0, theme::ACCENT, Stroke::new(1.5, Color32::WHITE));
        }
    } else if c.level.on() {
        pill(
            &p,
            pos2(avail.center().x, avail.top() + 22.0),
            "Drag along something that should be level or upright · Esc to cancel",
        );
    }
}

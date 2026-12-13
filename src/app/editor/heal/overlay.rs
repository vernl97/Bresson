//! Painting the heal overlay: the spot shapes and the visualize-spots map.

use eframe::egui::{self, Color32, Rect, Stroke, pos2};

use super::place::{SpotMap, to_pos2};
use super::*;
use crate::app::NlpApp;
use crate::app::widgets::pill;
use crate::engine::heal;
use crate::engine::settings::HealSpot;

impl NlpApp {
    /// Draw Visualize Spots over the picture, working the map out when it's gone.
    pub(crate) fn paint_spot_map(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        rect: Rect,
        level: f32,
    ) {
        let Some(neg) = &self.editor.preview.engine.neg else {
            return;
        };
        let (w, h) = (neg.width, neg.height);
        if self.editor.preview.spot_map.is_none() {
            let map = heal::spot_map(&neg.data, w, h);
            let tex = ctx.load_texture(
                "heal-spot-map",
                spot_map_image(&map, w, h, level),
                egui::TextureOptions::LINEAR,
            );
            self.editor.preview.spot_map = Some(SpotMap { map, level, tex });
        }
        let Some(m) = self.editor.preview.spot_map.as_mut() else {
            return;
        };
        if m.level != level {
            m.level = level;
            m.tex.set(
                spot_map_image(&m.map, w, h, level),
                egui::TextureOptions::LINEAR,
            );
        }
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(m.tex.id(), rect, uv, Color32::WHITE);
    }

    pub(crate) fn paint_heal_overlay(
        &mut self,
        ui: &mut egui::Ui,
        h: &HealEdit,
        spots: &[HealSpot],
        canvas: &CanvasMap,
        st: &HealPaintState<'_>,
    ) {
        let &HealPaintState {
            rect,
            avail,
            resp,
            hover,
            hovered,
            panning,
            overlay_on,
            brush,
        } = st;
        let p = ui.painter_at(rect.intersect(avail));
        if h.visualize {
            let ctx = ui.ctx().clone();
            self.paint_spot_map(&ctx, &p, rect, h.level);
        }
        for (n, spot) in spots.iter().enumerate() {
            if !spot_shown(h.overlay, overlay_on, n, h.selected) {
                continue;
            }
            let pts = spot_on_screen(canvas, spot);
            let r = canvas.screen_radius(spot.radius);
            if h.selected == Some(n) {
                let (c, from) = (
                    to_pos2(canvas.to_screen(spot.at)),
                    to_pos2(canvas.to_screen(spot.from)),
                );
                if spot.path.len() > 1 {
                    arrow(&p, c, from, 0.0, 0.0);
                } else {
                    arrow(&p, c, from, r, r);
                }
                outline(&p, &source_on_screen(canvas, spot), r, Color32::WHITE, 1.0);
                outline(&p, &pts, r, Color32::WHITE, 2.0);
            } else {
                let on = hovered.is_some_and(|(k, ..)| k == n);
                let alpha = if on { 230 } else { 120 };
                outline(&p, &pts, r, Color32::from_white_alpha(alpha), 1.0);
            }
        }
        if let Some(paint) = &h.paint {
            let pts: Vec<egui::Pos2> = paint
                .points
                .iter()
                .map(|uv| to_pos2(canvas.to_screen(*uv)))
                .collect();
            outline(&p, &pts, brush, Color32::WHITE, 1.5);
        }
        match hovered.map(|(_, grab, _)| grab) {
            Some(Grab::Rim) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNeSw),
            Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
            None => {
                if let Some(pos) = hover.filter(|_| h.drag.is_none() && !panning) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    ring(&p, pos, brush, Color32::from_white_alpha(200), 1.0);
                }
            }
        }
        if h.drag.is_some() || (panning && resp.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if panning && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if spots.is_empty() && h.paint.is_none() {
            let hint = if self.editor.zoom.is_some() {
                "Click a speck or paint over a hair to heal it · [ ] change the size · Space-drag to pan"
            } else {
                "Click a speck or paint over a hair to heal it · [ ] change the size"
            };
            pill(
                ui.painter(),
                pos2(avail.center().x, avail.top() + 22.0),
                hint,
            );
        }
    }
}

pub(crate) struct HealPaintState<'a> {
    pub(super) rect: Rect,
    pub(super) avail: Rect,
    pub(super) resp: &'a egui::Response,
    pub(super) hover: Option<egui::Pos2>,
    pub(super) hovered: Option<(usize, Grab, egui::Pos2)>,
    pub(super) panning: bool,
    pub(super) overlay_on: bool,
    pub(super) brush: f32,
}

/// The outline of a spot's shape: a circle, or a stroke's brush circles where they
/// reach out of the stroke.
fn outline(p: &egui::Painter, pts: &[egui::Pos2], r: f32, light: Color32, width: f32) {
    if pts.len() < 2 {
        if let Some(c) = pts.first() {
            ring(p, *c, r, light, width);
        }
        return;
    }
    if r < 2.0 {
        let line: Vec<egui::Pos2> = pts.to_vec();
        p.add(egui::Shape::line(
            line.clone(),
            Stroke::new(width + 1.5, Color32::from_black_alpha(130)),
        ));
        p.add(egui::Shape::line(line, Stroke::new(width, light)));
        return;
    }
    let raw: Vec<[f32; 2]> = pts.iter().map(|q| [q.x, q.y]).collect();
    let centre = heal::Polyline::new(raw.clone(), r + 2.0);
    const STEPS: usize = 32;
    let mut segs = Vec::new();
    let tol = 0.05 * r + 0.5;
    for c in heal::resample(&raw, r / 3.0) {
        let on: Vec<Option<egui::Pos2>> = (0..=STEPS)
            .map(|k| {
                let a = std::f32::consts::TAU * k as f32 / STEPS as f32;
                let q = [c[0] + a.cos() * r, c[1] + a.sin() * r];
                (centre.dist(q) >= r - tol).then_some(pos2(q[0], q[1]))
            })
            .collect();
        for w in on.windows(2) {
            if let (Some(a), Some(b)) = (w[0], w[1]) {
                segs.push([a, b]);
            }
        }
    }
    let shadow = Stroke::new(width + 1.5, Color32::from_black_alpha(130));
    for s in &segs {
        p.line_segment(*s, shadow);
    }
    for s in &segs {
        p.line_segment(*s, Stroke::new(width, light));
    }
}

/// A circle that reads on any picture: light over a dark edge.
pub(crate) fn ring(p: &egui::Painter, c: egui::Pos2, r: f32, light: Color32, width: f32) {
    p.circle_stroke(
        c,
        r,
        Stroke::new(width + 1.5, Color32::from_black_alpha(130)),
    );
    p.circle_stroke(c, r, Stroke::new(width, light));
}

/// The line from a spot to its source, between their circles, ending in an arrowhead.
fn arrow(p: &egui::Painter, from: egui::Pos2, to: egui::Pos2, from_r: f32, to_r: f32) {
    let d = to - from;
    let len = d.length();
    // Too little room between the circles for an arrow to read.
    if len <= from_r + to_r + 5.0 {
        return;
    }
    let u = d / len;
    let n = u.rot90();
    let (a, b) = (from + u * from_r, to - u * to_r);
    let head = (len - from_r - to_r).min(7.0);
    let wings = [b - u * head + n * head / 2.0, b - u * head - n * head / 2.0];
    let shadow = Stroke::new(2.5, Color32::from_black_alpha(130));
    let light = Stroke::new(1.0, Color32::WHITE);
    p.line_segment([a, b], shadow);
    p.line_segment([a, b], light);
    p.add(egui::Shape::convex_polygon(
        vec![b, wings[0], wings[1]],
        Color32::WHITE,
        Stroke::new(0.5, Color32::from_black_alpha(130)),
    ));
}

fn spot_map_image(map: &[f32], w: usize, h: usize, level: f32) -> egui::ColorImage {
    let gain = 100f32.powf(level);
    let px = map
        .iter()
        .map(|v| Color32::from_gray(((v * gain).min(1.0) * 255.0) as u8))
        .collect();
    egui::ColorImage::new([w, h], px)
}

pub(super) fn spot_shown(
    overlay: ToolOverlay,
    overlay_on: bool,
    n: usize,
    selected: Option<usize>,
) -> bool {
    match overlay {
        ToolOverlay::Always => true,
        ToolOverlay::Auto => overlay_on,
        ToolOverlay::Selected => selected == Some(n),
        ToolOverlay::Never => false,
    }
}

/// A spot's brush centres on screen.
pub(super) fn spot_on_screen(canvas: &CanvasMap, spot: &HealSpot) -> Vec<egui::Pos2> {
    spot.points()
        .iter()
        .map(|uv| to_pos2(canvas.to_screen(*uv)))
        .collect()
}

/// Where a spot is copied from: its shape moved to `from`.
pub(super) fn source_on_screen(canvas: &CanvasMap, spot: &HealSpot) -> Vec<egui::Pos2> {
    let d = [spot.from[0] - spot.at[0], spot.from[1] - spot.at[1]];
    spot.points()
        .iter()
        .map(|uv| to_pos2(canvas.to_screen([uv[0] + d[0], uv[1] + d[1]])))
        .collect()
}

/// Distance from `pos` to the line through `pts` (to the point, for one).
pub(super) fn shape_dist(pts: &[egui::Pos2], pos: egui::Pos2) -> f32 {
    let line = |a: egui::Pos2, b: egui::Pos2| {
        let ab = b - a;
        let t = if ab.length_sq() > 0.0 {
            ((pos - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (pos - (a + ab * t)).length()
    };
    match pts {
        [] => f32::INFINITY,
        [a] => (pos - *a).length(),
        _ => pts
            .windows(2)
            .map(|w| line(w[0], w[1]))
            .fold(f32::INFINITY, f32::min),
    }
}

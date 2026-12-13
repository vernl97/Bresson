//! Heal-tool interaction on the canvas: dragging shapes and rims, panning,
//! and what a click or drag hits.

use eframe::egui::{self, Rect};

use super::Tool;
use super::overlay::{HealPaintState, shape_dist, source_on_screen, spot_on_screen, spot_shown};
use super::place::{from_pos2, rect2, to_pos2};
use super::*;
use crate::app::NlpApp;
use crate::engine::settings::HealSpot;
use crate::session::tools::heal::{MAX_RADIUS, MIN_RADIUS};

impl NlpApp {
    pub(crate) fn heal_overlay(
        &mut self,
        ui: &mut egui::Ui,
        resp: &egui::Response,
        rect: Rect,
        avail: Rect,
        i: usize,
    ) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        let Some(mut h) = self.editor.heal().cloned() else {
            return;
        };
        let s = &self.session.frames[i].sc.settings;
        let canvas = CanvasMap::new(&src, s, rect2(rect));
        let mut spots = s.heal.clone();
        // An undo can take the selected spot away.
        h.selected = h.selected.filter(|n| *n < spots.len());
        if h.drag.as_ref().is_some_and(|d| d.index >= spots.len()) {
            h.drag = None;
        }

        // Which shapes are on show, and so can be picked up.
        let overlay_on = resp.hovered() || resp.dragged();
        let overlay = h.overlay;

        // Space-drag pans a zoomed picture, as in the dodge & burn brush.
        let space = ui.input(|inp| inp.key_down(egui::Key::Space));
        let panning = space && self.editor.zoom.is_some() && h.drag.is_none() && h.paint.is_none();
        let brush = canvas.screen_radius(h.radius);
        if resp.drag_started()
            && !panning
            && let Some(origin) = ui.input(|inp| inp.pointer.press_origin())
        {
            if let Some((n, grab, c)) =
                hit_spot(&canvas, &spots, h.selected, overlay, overlay_on, origin)
            {
                h.select(n, &spots[n]);
                h.drag = Some(HealDrag {
                    index: n,
                    grab,
                    spot: spots[n].clone(),
                    offset: [c.x - origin.x, c.y - origin.y],
                });
            } else if rect.contains(origin) {
                // A drag away from the spots paints a stroke.
                h.selected = None;
                h.paint = Some(HealPaint {
                    points: vec![canvas.to_uv(from_pos2(origin))],
                    start: from_pos2(origin),
                    last: from_pos2(origin),
                    moved: false,
                });
            }
        }
        if resp.dragged() {
            match (&mut h.drag, &mut h.paint, resp.interact_pointer_pos()) {
                (Some(d), _, Some(pos)) => match d.grab {
                    Grab::Spot => {
                        d.spot.at =
                            canvas.to_uv(from_pos2(pos + egui::vec2(d.offset[0], d.offset[1])))
                    }
                    Grab::Source => {
                        d.spot.from =
                            canvas.to_uv(from_pos2(pos + egui::vec2(d.offset[0], d.offset[1])))
                    }
                    Grab::Rim => {
                        let c = to_pos2(canvas.to_screen(d.spot.at));
                        let unit = canvas.screen_radius(1.0).max(1e-6);
                        d.spot.radius = ((pos - c).length() / unit).clamp(MIN_RADIUS, MAX_RADIUS);
                        h.radius = d.spot.radius;
                    }
                },
                (None, Some(paint), Some(pos)) => {
                    let pos = pos.clamp(rect.min, rect.max);
                    paint.moved |= (pos - to_pos2(paint.start)).length() > CLICK_SLOP;
                    if (pos - to_pos2(paint.last)).length() >= (brush / 3.0).max(2.0) {
                        paint.points.push(canvas.to_uv(from_pos2(pos)));
                        paint.last = from_pos2(pos);
                    }
                }
                _ if panning => {
                    self.editor.zoom_anim = None;
                    self.editor.pan += resp.drag_delta();
                }
                _ => {}
            }
        }
        let (released, painted) = if resp.drag_stopped() {
            (h.drag.take(), h.paint.take())
        } else {
            (None, None)
        };

        // The spots as they will be, painted before any commit reorders them.
        if let Some(d) = h.drag.as_ref().or(released.as_ref()) {
            spots[d.index] = d.spot.clone();
        }
        if h.pending
            && let Some(n) = h.selected
        {
            spots[n].radius = h.radius;
        }
        let hover = resp.hover_pos().filter(|pos| rect.contains(*pos));
        let busy = h.drag.is_some() || h.paint.is_some();
        let hovered = hover
            .filter(|_| !busy && !panning)
            .and_then(|pos| hit_spot(&canvas, &spots, h.selected, overlay, overlay_on, pos));

        self.paint_heal_overlay(
            ui,
            &h,
            &spots,
            &canvas,
            &HealPaintState {
                rect,
                avail,
                resp,
                hover,
                hovered,
                panning,
                overlay_on,
                brush,
            },
        );

        let clicked = resp
            .clicked()
            .then(|| resp.interact_pointer_pos())
            .flatten()
            .filter(|pos| rect.contains(*pos));
        let click_hit =
            clicked.and_then(|pos| hit_spot(&canvas, &spots, h.selected, overlay, overlay_on, pos));
        if let Some((n, ..)) = click_hit {
            h.select(n, &spots[n]);
        }
        self.editor.put_back(Tool::Heal(h.clone()), true);
        if let Some(d) = released {
            self.edit_spots(i, |list| {
                if let Some(slot) = list.get_mut(d.index) {
                    *slot = d.spot;
                }
            });
        }
        if let (Some(pos), None) = (clicked, click_hit) {
            self.place_spot(i, &[canvas.to_uv(from_pos2(pos))], &h, &canvas);
        }
        if let Some(paint) = painted {
            if paint.moved && paint.points.len() > 1 {
                self.place_spot(i, &paint.points, &h, &canvas);
            } else {
                self.place_spot(i, &[canvas.to_uv(paint.start)], &h, &canvas);
            }
        }
    }
}

fn hit_spot(
    canvas: &CanvasMap,
    spots: &[HealSpot],
    selected: Option<usize>,
    overlay: ToolOverlay,
    overlay_on: bool,
    pos: egui::Pos2,
) -> Option<(usize, Grab, egui::Pos2)> {
    if let Some(n) = selected.filter(|n| spot_shown(overlay, overlay_on, *n, selected)) {
        let spot = &spots[n];
        let r = canvas.screen_radius(spot.radius);
        if shape_dist(&source_on_screen(canvas, spot), pos) <= r.max(6.0) {
            return Some((n, Grab::Source, to_pos2(canvas.to_screen(spot.from))));
        }
    }
    // The latest spot lies on top.
    spots.iter().enumerate().rev().find_map(|(n, spot)| {
        if !spot_shown(overlay, overlay_on, n, selected) {
            return None;
        }
        let r = canvas.screen_radius(spot.radius);
        let c = to_pos2(canvas.to_screen(spot.at));
        if spot.path.len() > 1 {
            let d = shape_dist(&spot_on_screen(canvas, spot), pos);
            return (d < r.max(4.0)).then_some((n, Grab::Spot, c));
        }
        let d = (pos - c).length();
        if (d - r).abs() <= RIM_GRAB {
            Some((n, Grab::Rim, c))
        } else if d < r {
            Some((n, Grab::Spot, c))
        } else {
            None
        }
    })
}

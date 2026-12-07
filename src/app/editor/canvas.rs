//! Editor canvas: zoom/pan animation, preview painting, split view, eyedropper,
//! info overlay, and context menu.

use eframe::egui::{self, Color32, Rect, RichText, Sense, Stroke, pos2, vec2};

use super::super::widgets::{self, pill, theme};
use super::super::{NlpApp, gpu};
use super::{Pick, rotate_insets};
use crate::engine::decode;
use crate::engine::pipeline;
use crate::engine::settings::{FilmBase, WbMode};

/// A requested zoom change, resolved in the canvas where the geometry is known.
#[derive(Clone, Copy)]
pub(super) enum ZoomReq {
    /// Multiply the zoom around the canvas centre.
    Factor(f32),
    /// Double-click: zoom into this point, or back to fit when zoomed.
    Toggle(egui::Pos2),
    /// Go to this display scale (e.g. 100 %), around the canvas centre.
    Absolute(f32),
}

/// A running zoom/pan animation.
#[derive(Clone, Copy)]
pub(super) struct ZoomAnim {
    from_z: f32,
    to_z: f32,
    to_fit: bool,
    from_pan: egui::Vec2,
    to_pan: egui::Vec2,
    start: f64,
}

const ZOOM_ANIM_SECS: f64 = 0.25;

impl NlpApp {
    /// Zoom by `factor` keeping the image point under `rel` (cursor relative
    /// to the canvas centre) fixed.
    fn zoom_by(&mut self, factor: f32, fit: f32, rel: egui::Vec2) {
        self.editor.zoom_anim = None;
        let cur = self.editor.zoom.unwrap_or(fit);
        let next = (cur * factor).clamp(fit, 8.0f32.max(fit));
        if next <= fit * 1.001 && factor < 1.0 {
            self.editor.zoom = None;
            self.editor.pan = egui::Vec2::ZERO;
        } else {
            let k = next / cur;
            self.editor.pan = (self.editor.pan - rel) * k + rel;
            self.editor.zoom = Some(next);
        }
    }

    fn step_zoom_and_pan(&mut self, ui: &egui::Ui, avail: Rect, ts: egui::Vec2, fit: f32) {
        let center = avail.center();
        let now = ui.input(|inp| inp.time);
        let max_pan = |z: f32| ((ts * z - avail.size()) * 0.5).max(egui::Vec2::ZERO);
        // Turn a zoom request into an animation from the current view.
        if let Some(req) = self.editor.zoom_req.take() {
            let cur_z = self.editor.zoom.unwrap_or(fit);
            let cur_pan = self.editor.pan;
            let (to_z, to_pan, to_fit) = match req {
                ZoomReq::Factor(f) => {
                    let z = (cur_z * f).clamp(fit, 8.0);
                    if z <= fit * 1.001 {
                        (fit, egui::Vec2::ZERO, true)
                    } else {
                        (z, cur_pan * (z / cur_z), false)
                    }
                }
                ZoomReq::Absolute(a) => {
                    let z = a.clamp(fit, 8.0f32.max(fit));
                    if z <= fit * 1.001 {
                        (fit, egui::Vec2::ZERO, true)
                    } else {
                        (z, cur_pan * (z / cur_z), false)
                    }
                }
                ZoomReq::Toggle(pos) => {
                    if self.editor.zoom.is_some() {
                        (fit, egui::Vec2::ZERO, true)
                    } else {
                        // Keep the clicked image point under the cursor.
                        let z = (fit * 2.5).clamp(fit * 1.5, 4.0f32.max(fit * 1.5));
                        let rect_now = Rect::from_center_size(center + cur_pan, ts * cur_z);
                        let u = (pos - rect_now.min) / cur_z;
                        let pan = pos - center + ts * z * 0.5 - u * z;
                        (z, pan, false)
                    }
                }
            };
            let to_pan = to_pan.clamp(-max_pan(to_z), max_pan(to_z));
            self.editor.zoom_anim = Some(ZoomAnim {
                from_z: cur_z,
                to_z,
                to_fit,
                from_pan: cur_pan,
                to_pan,
                start: now,
            });
        }
        if let Some(a) = self.editor.zoom_anim {
            let t = ((now - a.start) / ZOOM_ANIM_SECS).clamp(0.0, 1.0) as f32;
            let e = 1.0 - (1.0 - t).powi(3);
            if t >= 1.0 {
                self.editor.zoom = if a.to_fit { None } else { Some(a.to_z) };
                self.editor.pan = a.to_pan;
                self.editor.zoom_anim = None;
            } else {
                // Geometric interpolation feels uniform when zooming.
                self.editor.zoom = Some(a.from_z * (a.to_z / a.from_z).powf(e));
                self.editor.pan = a.from_pan + (a.to_pan - a.from_pan) * e;
                ui.ctx().request_repaint();
            }
        } else if let Some(z) = self.editor.zoom
            && z <= fit
        {
            self.editor.zoom = None;
            self.editor.pan = egui::Vec2::ZERO;
        }
        // Zoom with ⌘/Ctrl + scroll or pinch (about the cursor); scroll pans
        // when zoomed. Applied before the geometry below so it takes effect
        // in the same frame.
        if let Some(hover) = ui
            .input(|inp| inp.pointer.hover_pos())
            .filter(|h| avail.contains(*h))
        {
            let (zoom_delta, scroll) = ui.input(|inp| (inp.zoom_delta(), inp.smooth_scroll_delta));
            if zoom_delta != 1.0 {
                self.zoom_by(zoom_delta, fit, hover - center);
            } else if self.editor.zoom.is_some() && scroll != egui::Vec2::ZERO {
                self.editor.zoom_anim = None;
                self.editor.pan += scroll;
            }
        }
    }

    pub(super) fn canvas(&mut self, ui: &mut egui::Ui, i: usize) {
        let avail = ui.max_rect();
        let Some([tw, th]) = self.editor.preview.size else {
            if let Some(e) = self.editor.load_error().map(str::to_owned) {
                let mut retry = false;
                ui.vertical_centered(|ui| {
                    ui.add_space((avail.height() * 0.5 - 40.0).max(0.0));
                    ui.label(RichText::new("Couldn't open this frame").color(theme::TEXT));
                    ui.add_space(4.0);
                    ui.label(RichText::new(e).small().color(theme::MUTED));
                    ui.add_space(10.0);
                    retry = ui.add(widgets::ghost("Try again")).clicked();
                });
                if retry {
                    self.load_editor_image(i);
                }
                return;
            }
            ui.centered_and_justified(|ui| {
                ui.add(egui::Spinner::new().size(24.0).color(theme::MUTED));
            });
            return;
        };
        let cropping = self.editor.crop().is_some();
        let margin = vec2(32.0, 32.0);
        let ts = vec2(tw as f32, th as f32);
        let fit = ((avail.width() - margin.x) / ts.x)
            .min((avail.height() - margin.y) / ts.y)
            .max(0.01);
        self.step_zoom_and_pan(ui, avail, ts, fit);

        let scale = self.editor.zoom.unwrap_or(fit);
        let size = ts * scale;
        // Clamp pan so the image never leaves the canvas entirely.
        let maxp = ((size - avail.size()) * 0.5).max(egui::Vec2::ZERO);
        self.editor.pan = self.editor.pan.clamp(-maxp, maxp);
        let rect = Rect::from_center_size(avail.center() + self.editor.pan, size);
        let resp = ui.allocate_rect(avail, Sense::click_and_drag());

        let split = self.paint_preview(ui, avail, rect, cropping);

        if cropping {
            self.crop_overlay(ui, &resp, rect, avail);
        } else if let Some(pick) = self.editor.pick() {
            let p = ui.painter_at(avail);
            let label = match pick {
                Pick::WhiteBalance => "Click a neutral grey area · Esc to cancel",
                Pick::FilmBase => "Click the unexposed film border · Esc to cancel",
            };
            pill(&p, pos2(avail.center().x, avail.top() + 22.0), label);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos()
                    && rect.contains(pos)
                {
                    let u = (pos.x - rect.left()) / rect.width();
                    let v = (pos.y - rect.top()) / rect.height();
                    self.do_pick(i, pick, u, v);
                }
                self.editor.close_tool();
            }
        } else if self.editor.heal().is_some() {
            self.heal_overlay(ui, &resp, rect, avail, i);
        } else if self.editor.burn().is_some() {
            self.burn_overlay(ui, &resp, rect, avail, i);
        } else {
            if resp.dragged() && self.editor.zoom.is_some() {
                self.editor.zoom_anim = None;
                self.editor.pan += resp.drag_delta();
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if resp.hovered() && self.editor.zoom.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if resp.double_clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.editor.zoom_req = Some(ZoomReq::Toggle(pos));
                ui.ctx().request_repaint();
            }
        }
        if !cropping
            && self.editor.pick().is_none()
            && self.editor.heal().is_none()
            && self.editor.burn().is_none()
        {
            resp.context_menu(|ui| self.canvas_menu(ui, i));
        }

        let p = ui.painter_at(avail);
        if self.editor.before && !cropping {
            pill(&p, pos2(avail.left() + 44.0, avail.top() + 22.0), "Before");
        }
        if split {
            pill(&p, pos2(avail.left() + 44.0, avail.top() + 22.0), "Before");
            pill(&p, pos2(avail.right() - 40.0, avail.top() + 22.0), "After");
        }
        if self.editor.preview.clip_tex.is_some() && !cropping {
            pill(
                &p,
                pos2(avail.center().x, avail.top() + 22.0),
                "Clipping · red: blown highlights · blue: blocked shadows · J",
            );
        }
        if cropping {
            return;
        }
        // Pixel readout: output RGB and the negative's density above base.
        if let Some(pos) = resp.hover_pos().filter(|p| rect.contains(*p)) {
            let u = (pos.x - rect.left()) / rect.width();
            let v = (pos.y - rect.top()) / rect.height();
            if let Some(text) = self.readout(u, v) {
                let w = p
                    .layout_no_wrap(text.clone(), theme::medium(12.0), theme::TEXT)
                    .size()
                    .x;
                pill(
                    &p,
                    pos2(
                        avail.left() + 16.0 + (w + 22.0) / 2.0,
                        avail.bottom() - 22.0,
                    ),
                    &text,
                );
            }
        }
    }

    fn paint_preview(
        &mut self,
        ui: &mut egui::Ui,
        avail: Rect,
        rect: Rect,
        cropping: bool,
    ) -> bool {
        let p = ui.painter_at(avail);
        p.add(
            egui::Shadow {
                offset: [0, 6],
                blur: 28,
                spread: 0,
                color: Color32::from_black_alpha(90),
            }
            .as_shape(rect, 0.0),
        );
        let full_uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        match (
            &self.editor.preview.gpu_neg,
            &self.editor.preview.gpu_view,
            &self.editor.preview.tex,
        ) {
            (Some(n), Some(v), _) if self.gpu => {
                gpu_paint_clipped(&p, rect, avail, 0, n, v, [0.0, 0.0, 1.0, 1.0])
            }
            (_, _, Some(t)) => {
                p.image(t.id(), rect, full_uv, Color32::WHITE);
            }
            _ => {}
        }
        if let Some(t) = self.editor.preview.clip_tex.as_ref().filter(|_| !cropping) {
            p.image(t.id(), rect, full_uv, Color32::WHITE);
        }
        let split = !cropping
            && (self.editor.preview.before_tex.is_some()
                || self.editor.preview.gpu_before.is_some());
        if split {
            let k = self.editor.split_pos;
            let x = rect.left() + rect.width() * k;
            let left = Rect::from_min_max(rect.min, pos2(x, rect.bottom()));
            match (
                &self.editor.preview.gpu_neg,
                &self.editor.preview.gpu_before,
                &self.editor.preview.before_tex,
            ) {
                (Some(n), Some(b), _) => {
                    gpu_paint_clipped(&p, left, avail, 1, n, b, [0.0, 0.0, k, 1.0])
                }
                (_, _, Some(t)) => {
                    p.image(
                        t.id(),
                        left,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(k, 1.0)),
                        Color32::WHITE,
                    );
                }
                _ => {}
            }
            let shown = rect.intersect(avail);
            p.line_segment(
                [pos2(x, shown.top()), pos2(x, shown.bottom())],
                Stroke::new(1.5, Color32::WHITE),
            );
            let knob = pos2(x, shown.center().y);
            p.circle_filled(knob, 9.0, Color32::WHITE);
            p.text(
                knob,
                egui::Align2::CENTER_CENTER,
                "↔",
                egui::FontId::proportional(11.0),
                theme::CANVAS,
            );
            let handle =
                Rect::from_center_size(pos2(x, shown.center().y), vec2(24.0, shown.height()));
            let h = ui.interact(handle, ui.id().with("split_handle"), Sense::drag());
            if h.hovered() || h.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if h.dragged()
                && let Some(pos) = h.interact_pointer_pos()
            {
                self.editor.split_pos = ((pos.x - rect.left()) / rect.width()).clamp(0.02, 0.98);
            }
        }
        split
    }

    /// The text toggled with I, at the canvas's top left: name, roll and the
    /// frame's conversion state, as in Lightroom's info overlay.
    pub(super) fn info_overlay(&self, ui: &egui::Ui, i: usize) {
        if !self.editor.info || self.editor.crop().is_some() {
            return;
        }
        let f = &self.frames[i];
        let s = &f.sc.settings;
        let mut lines: Vec<String> = vec![f.name.clone()];
        lines.extend(self.roll_display_name());
        if let Some(src) = self.editor.src() {
            let info = &src.info;
            lines.push(format!("{} × {} px", info.full_width, info.full_height));
        }
        if self.editor.before {
            lines.push("Before: without slider edits".into());
        } else if f.sc.is_converted() {
            if f.is_roll() {
                lines.push("Roll balance".into());
            }
            lines.push(s.tone_profile.label().to_string());
        } else {
            lines.push("Not converted".into());
        }
        let rect = ui.max_rect();
        let mut pos = rect.left_top() + vec2(16.0, 14.0);
        let p = ui.painter();
        for (k, line) in lines.iter().enumerate() {
            let (font, color) = if k == 0 {
                (theme::medium(13.5), theme::TEXT)
            } else {
                (egui::FontId::proportional(11.5), theme::MUTED)
            };
            let g = p.layout_no_wrap(line.clone(), font, color);
            let h = g.size().y;
            p.galley(pos, g, color);
            pos.y += h + 2.0;
        }
    }

    /// Right-click menu on the preview.
    fn canvas_menu(&mut self, ui: &mut egui::Ui, i: usize) {
        let before = self.frames[i].sc.settings.clone();
        let mut s = before.clone();
        let converted = self.frames[i].sc.is_converted();
        if ui
            .button("Auto")
            .on_hover_text("Detect the frame and open it in Crop & straighten")
            .clicked()
        {
            self.enter_crop(i);
            self.detect_frame(i);
            ui.close();
        }
        if ui.button("Crop & straighten…").clicked() {
            self.enter_crop(i);
            ui.close();
        }
        ui.separator();
        if ui.button("Rotate left").clicked() {
            s.rotation = (s.rotation + 3) % 4;
            s.crop = rotate_insets(s.crop, false);
            ui.close();
        }
        if ui.button("Rotate right").clicked() {
            s.rotation = (s.rotation + 1) % 4;
            s.crop = rotate_insets(s.crop, true);
            ui.close();
        }
        if ui.button("Flip horizontally").clicked() {
            s.flip_h = !s.flip_h;
            s.crop = [s.crop[2], s.crop[1], s.crop[0], s.crop[3]];
            ui.close();
        }
        ui.separator();
        if ui.button("Pick white balance").clicked() {
            self.set_pick(Some(Pick::WhiteBalance));
            ui.close();
        }
        if ui.button("Pick film base").clicked() {
            self.set_pick(Some(Pick::FilmBase));
            ui.close();
        }
        ui.separator();
        if widgets::checkbox(ui, &mut self.editor.before.clone(), "Before / after").clicked() {
            self.editor.before = !self.editor.before;
            self.editor.split = false;
            self.editor.preview.dirty = true;
            ui.close();
        }
        if widgets::checkbox(ui, &mut self.editor.split.clone(), "Split view").clicked() {
            self.editor.split = !self.editor.split;
            self.editor.before = false;
            self.editor.preview.dirty = true;
            ui.close();
        }
        if converted
            && widgets::checkbox(ui, &mut self.editor.clip_view.clone(), "Show clipping").clicked()
        {
            self.editor.clip_view = !self.editor.clip_view;
            self.editor.preview.dirty = true;
            ui.close();
        }
        if ui
            .button(if self.editor.zoom.is_some() {
                "Zoom to fit"
            } else {
                "Zoom in"
            })
            .clicked()
        {
            self.editor.zoom_req = Some(if self.editor.zoom.is_some() {
                ZoomReq::Absolute(0.0)
            } else {
                ZoomReq::Factor(2.0)
            });
            ui.close();
        }
        ui.separator();
        if ui.button("Reset edits").clicked() {
            self.reset_edits(i, &mut s);
            ui.close();
        }
        self.apply_change(i, &before, s);
    }

    /// "RGB 231 220 198 · D 0.42 0.51 0.63" at (u, v) of the preview.
    fn readout(&self, u: f32, v: f32) -> Option<String> {
        let [w, h] = self.editor.preview.px_size;
        if self.editor.preview.px.len() != w * h || w == 0 {
            return None;
        }
        let rgb = sample(&self.editor.preview.px, w, h, u, v, 1)
            .map(|c| (c.clamp(0.0, 1.0) * 255.0).round());
        let mut text = format!("RGB {} {} {}", rgb[0], rgb[1], rgb[2]);
        if let Some(neg) = &self.editor.preview.neg {
            let d = sample(&neg.data, neg.width, neg.height, u, v, 1);
            text += &format!("  ·  D {:.2} {:.2} {:.2}", d[0], d[1], d[2]);
        }
        Some(text)
    }

    fn do_pick(&mut self, i: usize, pick: Pick, u: f32, v: f32) {
        let before = self.frames[i].sc.settings.clone();
        let mut s = before.clone();
        match pick {
            Pick::WhiteBalance => {
                let Some(neg) = &self.editor.preview.neg else {
                    return;
                };
                let f = &self.frames[i];
                let Some(levels) =
                    pipeline::levels_for(&s, f.sc.analysis.as_ref(), f.sc.roll.as_ref())
                else {
                    self.toast("Convert the negative first, then pick a neutral.", true);
                    return;
                };
                let avg = sample(&neg.data, neg.width, neg.height, u, v, 3).map(|d| d as f64);
                match crate::engine::curve::eyedropper_wb(avg, &levels, &s) {
                    Ok((t, n)) => {
                        s.wb_temp = (t * 100.0).round() / 100.0;
                        s.wb_tint = (n * 100.0).round() / 100.0;
                        s.wb_mode = WbMode::Custom;
                    }
                    Err(msg) => {
                        self.toast(msg, true);
                        return;
                    }
                }
            }
            Pick::FilmBase => {
                let Some(src) = self.editor.src() else { return };
                let (d, w, h) = decode::geometry(
                    &src.data,
                    src.width,
                    src.height,
                    s.rotation,
                    s.flip_h,
                    s.straighten,
                    s.crop,
                );
                s.film_base_sample = sample(&d, w, h, u, v, 4);
                s.film_base = FilmBase::Sampled;
            }
        }
        self.apply_change(i, &before, s);
    }
}

/// Average a (2r+1)² neighbourhood at normalised coordinates.
fn sample(d: &[[f32; 3]], w: usize, h: usize, u: f32, v: f32, r: isize) -> [f32; 3] {
    let cx = (u.clamp(0.0, 1.0) * (w as f32 - 1.0)).round() as isize;
    let cy = (v.clamp(0.0, 1.0) * (h as f32 - 1.0)).round() as isize;
    let mut acc = [0.0f32; 3];
    let mut n: f32 = 0.0;
    for y in (cy - r).max(0)..=(cy + r).min(h as isize - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(w as isize - 1) {
            let p = d[y as usize * w + x as usize];
            for c in 0..3 {
                acc[c] += p[c];
            }
            n += 1.0;
        }
    }
    acc.map(|v| v / n.max(1.0))
}

/// Draw the part of `rect` that lies inside `clip`. The GPU callback's
/// viewport is clipped to the canvas, so a zoomed rectangle has to be cut down
/// together with its UVs, otherwise the whole image is squeezed into the view.
fn gpu_paint_clipped(
    painter: &egui::Painter,
    rect: Rect,
    clip: Rect,
    slot: u8,
    neg: &std::sync::Arc<gpu::NegData>,
    view: &std::sync::Arc<gpu::ViewData>,
    part: [f32; 4],
) {
    let vis = rect.intersect(clip);
    if vis.width() <= 0.0 || vis.height() <= 0.0 {
        return;
    }
    let fx = |x: f32| (x - rect.left()) / rect.width();
    let fy = |y: f32| (y - rect.top()) / rect.height();
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let uv = [
        lerp(part[0], part[2], fx(vis.left())),
        lerp(part[1], part[3], fy(vis.top())),
        lerp(part[0], part[2], fx(vis.right())),
        lerp(part[1], part[3], fy(vis.bottom())),
    ];
    gpu::paint(painter, vis, slot, neg, view, uv);
}

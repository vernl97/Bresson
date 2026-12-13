//! Editor canvas: zoom/pan animation, preview painting, split view, eyedropper,
//! info overlay, and context menu.
//!
//! `NlpApp::canvas` lays the view out and hands the work to the submodules:
//! zoom/pan input and animation (`zoom`), the preview, split view and pixel
//! readout (`paint`), and the context menu and eyedropper (`menu`).

use eframe::egui::{self, Rect, RichText, Sense, pos2, vec2};

use super::Pick;
use crate::app::NlpApp;
use crate::app::widgets::{self, pill, theme};
use crate::session::Action;

mod menu;
mod paint;
mod zoom;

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

impl NlpApp {
    pub(super) fn canvas(&mut self, ui: &mut egui::Ui, i: usize) {
        let avail = ui.max_rect();
        let Some([tw, th]) = self.editor.preview.engine.size else {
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
                    self.dispatch(Action::OpenEditor {
                        index: i,
                        retry_if_failed: true,
                    });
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

    /// The text toggled with I, at the canvas's top left: name, roll and the
    /// frame's conversion state, as in Lightroom's info overlay.
    pub(super) fn info_overlay(&self, ui: &egui::Ui, i: usize) {
        if !self.editor.info || self.editor.crop().is_some() {
            return;
        }
        let f = &self.session.frames[i];
        let s = &f.sc.settings;
        let mut lines: Vec<String> = vec![f.name.clone()];
        lines.extend(self.session.roll_display_name());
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
}

/// Average a (2r+1)² neighbourhood at normalised coordinates.
pub(super) fn sample(d: &[[f32; 3]], w: usize, h: usize, u: f32, v: f32, r: isize) -> [f32; 3] {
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

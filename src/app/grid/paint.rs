//! Painting one cell: ground, picture, number, flags and hover
//! actions; plus the on-demand negative thumbnails.

use eframe::egui::{self, Color32, Rect, Sense, pos2, vec2};

use super::flags::{flag_slot, paint_flag_icon};
use super::widgets::{self, Icon, theme};
use super::{GridFilter, HEADER_H, HEADER_TEXT, TILE_RADIUS};
use super::{NlpApp, ProxyState, to_color_image};
use crate::app::jobs::JobResult;
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::*;
use crate::engine::sidecar::Flag;

impl NlpApp {
    /// One tile: its ground, the picture and the header row.
    pub(super) fn paint_cell(
        &self,
        ui: &egui::Ui,
        i: usize,
        img: Rect,
        cell: Rect,
        resp: &egui::Response,
        cx: &CellPaintCtx,
    ) {
        let &CellPaintCtx {
            negatives,
            roll_frames,
            now,
        } = cx;
        let f = &self.frames[i];
        let sel = self.selected.contains(&i);
        let p = ui.painter();
        // Rejected frames are dimmed among the others, not where they are
        // being reviewed.
        let dimmed = f.sc.flag == Flag::Reject && self.grid.filter != GridFilter::Rejected;
        let active = sel && self.active == Some(i);
        // Each frame is a tile holding its number, flags and picture. The ground
        // is the editor canvas's neutral grey, so a frame is judged on the same
        // tone in both views; hover and selection only lighten it.
        let hovered = ui.rect_contains_pointer(cell);
        let ground = if sel {
            theme::PRESSED
        } else if resp.hovered() || hovered {
            theme::HOVER
        } else {
            theme::CANVAS
        };
        p.rect_filled(cell, TILE_RADIUS, ground);
        let tex = if negatives {
            f.thumb_neg.as_ref().or(f.thumb.as_ref())
        } else {
            f.thumb.as_ref()
        };
        if tex.is_some() {
            p.rect_filled(
                img.translate(vec2(1.0, 1.0)),
                0.0,
                Color32::from_black_alpha(70),
            );
        }
        match (tex, &f.proxy) {
            (Some(t), _) => {
                let mut image = egui::Image::new((t.id(), t.size_vec2()));
                if dimmed {
                    image = image.tint(Color32::from_gray(80));
                }
                image.paint_at(ui, img);
            }
            (None, ProxyState::Failed(e)) => {
                resp.clone().on_hover_text(e);
                p.rect_filled(img, 0.0, theme::PANEL);
                widgets::paint_icon(
                    p,
                    Rect::from_center_size(img.center(), vec2(24.0, 24.0)),
                    Icon::Warn,
                    theme::ERR,
                );
            }
            _ => {
                // Loading shimmer.
                let a = (((now * 2.4 + i as f64 * 0.35).sin() * 0.5 + 0.5) * 10.0) as u8 + 6;
                p.rect_filled(img, 0.0, Color32::from_white_alpha(a));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        if sel {
            // Selected tiles get a soft outline, the lead frame a bright one.
            let color = if active {
                theme::TEXT
            } else {
                theme::TEXT.gamma_multiply(0.45)
            };
            p.rect_stroke(
                cell,
                TILE_RADIUS,
                egui::Stroke::new(1.5, color),
                egui::StrokeKind::Inside,
            );
        }
        // The flag sits where its hover button does, so it doesn't jump on hover.
        if !hovered {
            match f.sc.flag {
                Flag::Pick => paint_flag_icon(p, flag_slot(cell, 0), Flag::Pick, theme::OK, true),
                Flag::Reject => {
                    paint_flag_icon(p, flag_slot(cell, 1), Flag::Reject, theme::ERR, true)
                }
                Flag::None => {}
            }
        }
        // Header: frame number, status markers on the right, the name while hovered.
        let row_y = cell.top() + HEADER_H / 2.0;
        let mut x = cell.right() - 8.0;
        let converting = f.auto == crate::app::auto::AutoConvert::Queued
            || f.convert_ticket.is_some_and(|t| t.auto);
        let markers_right = x;
        if f.exporting {
            let a = ((now * 4.0).sin() * 0.35 + 0.65) as f32;
            p.circle_filled(pos2(x - 3.0, row_y), 3.0, theme::WARN.gamma_multiply(a));
            x -= 12.0;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }
        if converting {
            let a = ((now * 4.0).sin() * 0.35 + 0.65) as f32;
            p.circle_filled(pos2(x - 3.0, row_y), 3.0, theme::MUTED.gamma_multiply(a));
            x -= 12.0;
            ui.ctx().request_repaint();
        } else if !f.sc.is_converted() {
            p.circle_stroke(
                pos2(x - 3.0, row_y),
                2.5,
                egui::Stroke::new(1.0, theme::MUTED),
            );
            x -= 12.0;
        } else if !f.is_roll() && roll_frames > 0 {
            // Most of a roll is balanced together: only the exception is marked.
            p.circle_filled(pos2(x - 3.0, row_y), 3.0, theme::MUTED);
            x -= 12.0;
        }
        let markers = Rect::from_min_max(pos2(x, row_y - 8.0), pos2(markers_right, row_y + 8.0));
        if markers.width() > 6.0 {
            let mut tip = vec![if converting {
                "Converting…"
            } else if f.sc.is_converted() {
                "Converted"
            } else {
                "Not converted"
            }];
            if f.is_roll() {
                tip.push("balanced with the roll");
            } else if f.sc.is_converted() && roll_frames > 0 {
                tip.push("left out of the roll's balance");
            }
            if f.exporting {
                tip.push("exporting");
            }
            ui.interact(markers, ui.id().with(("markers", i)), Sense::hover())
                .on_hover_text(tip.join(" · "));
        }
        let dim = if dimmed { 0.6 } else { 1.0 };
        let number = if sel || hovered {
            theme::TEXT
        } else {
            theme::MUTED
        };
        let num = p.layout_no_wrap(
            format!("{:02}", i + 1),
            theme::medium(HEADER_TEXT),
            number.gamma_multiply(dim),
        );
        let nx = cell.left() + 8.0;
        p.galley(pos2(nx, row_y - num.size().y / 2.0), num, number);
        let name_x = flag_slot(cell, 2).left() + 4.0;
        let name_w = x - 4.0 - name_x;
        if hovered && name_w > 24.0 {
            let mut job = egui::text::LayoutJob::simple_singleline(
                f.name.clone(),
                egui::FontId::proportional(HEADER_TEXT),
                theme::TEXT,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
            let g = p.layout_job(job);
            p.galley(
                pos2(x - 4.0 - g.size().x, row_y - g.size().y / 2.0),
                g,
                theme::TEXT,
            );
        }
    }

    /// Start rendering the negative thumbnails the grid needs on the pool.
    pub fn render_negative_thumbs(&mut self, ctx: &egui::Context) {
        if !self.negatives_shown(ctx) {
            return;
        }
        const MAX_IN_FLIGHT: usize = 8;
        let mut in_flight = self.frames.iter().filter(|f| f.thumb_neg_rendering).count();
        let mut jobs = Vec::new();
        for f in self.frames.iter_mut() {
            if in_flight >= MAX_IN_FLIGHT {
                break;
            }
            if f.thumb_neg.is_some() || f.thumb_neg_rendering {
                continue;
            }
            let Some(src) = &f.thumb_src else { continue };
            let base = f.base_for(src);
            f.thumb_neg_rendering = true;
            jobs.push((f.path.clone(), src.clone(), f.sc.settings.clone(), base));
            in_flight += 1;
        }
        for (path, src, settings, base) in jobs {
            self.jobs.spawn(move || {
                let neg = pipeline::prepare_negative(&src, &settings, base);
                let px = Renderer::new(&settings, None, OutputSpace::Srgb).render(&neg, 0.0);
                let image = to_color_image(&px, neg.width, neg.height);
                JobResult::ThumbRendered {
                    path,
                    negative: true,
                    image,
                }
            });
        }
    }
}

/// Per-pass state shared across every tile painted in `grid`.
pub(super) struct CellPaintCtx {
    pub(super) negatives: bool,
    pub(super) roll_frames: usize,
    pub(super) now: f64,
}

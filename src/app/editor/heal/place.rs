//! Canvas geometry for the heal tool: source↔screen mapping, and placing a
//! spot or stroke from clicked canvas points.

use eframe::egui::{self, Rect, pos2};

use super::*;
use crate::app::NlpApp;
use crate::engine::decode::{GeometryMap, SourceImage};
use crate::engine::heal;
use crate::engine::settings::Settings;

/// Between source pixels of the normalised spot coordinates and the canvas.
pub(crate) struct CanvasMap {
    map: GeometryMap,
    w: f32,
    h: f32,
    long: f32,
    rect: Rect,
}

impl CanvasMap {
    /// For the source `src` drawn with `s`'s geometry into `rect`.
    pub(crate) fn new(src: &SourceImage, s: &Settings, rect: Rect) -> Self {
        Self {
            map: GeometryMap::new(
                src.width,
                src.height,
                s.rotation,
                s.flip_h,
                s.straighten,
                s.crop,
            ),
            w: src.width as f32,
            h: src.height as f32,
            long: src.width.max(src.height) as f32,
            rect,
        }
    }

    pub(crate) fn to_screen(&self, uv: [f32; 2]) -> egui::Pos2 {
        let (x, y) = self.map.to_view(uv[0] * self.w - 0.5, uv[1] * self.h - 0.5);
        let (ow, oh) = (self.map.out.0 as f32, self.map.out.1 as f32);
        pos2(
            self.rect.left() + (x + 0.5) / ow * self.rect.width(),
            self.rect.top() + (y + 0.5) / oh * self.rect.height(),
        )
    }

    pub(crate) fn to_uv(&self, pos: egui::Pos2) -> [f32; 2] {
        let (ow, oh) = (self.map.out.0 as f32, self.map.out.1 as f32);
        let x = (pos.x - self.rect.left()) / self.rect.width() * ow - 0.5;
        let y = (pos.y - self.rect.top()) / self.rect.height() * oh - 0.5;
        let (sx, sy) = self.map.to_source(x, y);
        [
            ((sx + 0.5) / self.w).clamp(0.0, 1.0),
            ((sy + 0.5) / self.h).clamp(0.0, 1.0),
        ]
    }

    /// A radius on the canvas, in screen points.
    pub(crate) fn screen_radius(&self, radius: f32) -> f32 {
        radius * self.long * self.rect.width() / self.map.out.0 as f32
    }

    /// Whether a source point shows inside the crop.
    pub(crate) fn visible(&self, uv: [f32; 2]) -> bool {
        self.rect.contains(self.to_screen(uv))
    }
}

/// The negative's [`heal::spot_map`] and its picture at the current sensitivity.
pub(crate) struct SpotMap {
    pub(super) map: Vec<f32>,
    pub(super) level: f32,
    pub(super) tex: egui::TextureHandle,
}

impl NlpApp {
    /// A new spot through `points` (one for a round spot, more for a painted
    /// stroke), its source found on the picture as healed so far.
    pub(crate) fn place_spot(
        &mut self,
        i: usize,
        points: &[[f32; 2]],
        h: &HealEdit,
        canvas: &CanvasMap,
    ) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        let Some(&first) = points.first() else {
            return;
        };
        let (at, path) = if points.len() > 1 {
            HealSpot::stroke(points)
        } else {
            (first, Vec::new())
        };
        let settings = &self.session.frames[i].sc.settings;
        let healed = (!settings.heal.is_empty())
            .then(|| heal::apply(&src.data, src.width, src.height, &settings.heal));
        let data = healed.as_deref().unwrap_or(&src.data);
        let from = heal::find_source(data, src.width, src.height, at, &path, h.radius, &|uv| {
            canvas.visible(uv)
        });
        let n = settings.heal.len();
        let spot = HealSpot {
            at,
            from,
            radius: h.radius,
            mode: h.mode,
            opacity: h.opacity,
            path,
        };
        self.edit_spots(i, |spots| spots.push(spot));
        if let Some(h) = self.editor.heal_mut() {
            h.selected = Some(n);
        }
    }
}

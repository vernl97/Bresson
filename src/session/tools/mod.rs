//! Shared geometry for the session tools.

pub mod burn;
pub mod crop;
pub mod heal;
#[cfg(test)]
mod tests;

use crate::engine::decode::{GeometryMap, SourceImage};
use crate::engine::settings::Settings;

/// A rectangle in canvas points, by its min and max corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect2 {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect2 {
    pub fn new(min: [f32; 2], max: [f32; 2]) -> Self {
        Self { min, max }
    }

    pub fn left(&self) -> f32 {
        self.min[0]
    }

    pub fn top(&self) -> f32 {
        self.min[1]
    }

    pub fn width(&self) -> f32 {
        self.max[0] - self.min[0]
    }

    pub fn height(&self) -> f32 {
        self.max[1] - self.min[1]
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }
}

/// Between source pixels of the normalised spot coordinates and the canvas.
pub struct CanvasMap {
    map: GeometryMap,
    w: f32,
    h: f32,
    long: f32,
    rect: Rect2,
}

impl CanvasMap {
    /// For the source `src` drawn with `s`'s geometry into `rect`.
    pub fn new(src: &SourceImage, s: &Settings, rect: Rect2) -> Self {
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

    pub fn to_screen(&self, uv: [f32; 2]) -> [f32; 2] {
        let (x, y) = self.map.to_view(uv[0] * self.w - 0.5, uv[1] * self.h - 0.5);
        let (ow, oh) = (self.map.out.0 as f32, self.map.out.1 as f32);
        [
            self.rect.left() + (x + 0.5) / ow * self.rect.width(),
            self.rect.top() + (y + 0.5) / oh * self.rect.height(),
        ]
    }

    pub fn to_uv(&self, pos: [f32; 2]) -> [f32; 2] {
        let (ow, oh) = (self.map.out.0 as f32, self.map.out.1 as f32);
        let x = (pos[0] - self.rect.left()) / self.rect.width() * ow - 0.5;
        let y = (pos[1] - self.rect.top()) / self.rect.height() * oh - 0.5;
        let (sx, sy) = self.map.to_source(x, y);
        [
            ((sx + 0.5) / self.w).clamp(0.0, 1.0),
            ((sy + 0.5) / self.h).clamp(0.0, 1.0),
        ]
    }

    /// A radius on the canvas, in screen points.
    pub fn screen_radius(&self, radius: f32) -> f32 {
        radius * self.long * self.rect.width() / self.map.out.0 as f32
    }

    /// Whether a source point shows inside the crop.
    pub fn visible(&self, uv: [f32; 2]) -> bool {
        self.rect.contains(self.to_screen(uv))
    }
}

/// Logarithmic 1..=100 slider value for a normalized brush radius in `min..=max`.
pub fn brush_size_of(radius: f32, min: f32, max: f32) -> f32 {
    1.0 + 99.0 * (radius / min).ln() / (max / min).ln()
}

pub fn brush_radius_of(size: f32, min: f32, max: f32) -> f32 {
    min * ((size - 1.0) / 99.0 * (max / min).ln()).exp()
}

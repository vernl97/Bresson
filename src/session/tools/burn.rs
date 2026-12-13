//! The dodge & burn brush's state: the current mode and brush settings, and
//! the stroke being painted until it is committed on release.

use super::{brush_radius_of, brush_size_of};
use crate::engine::settings::BurnStroke;
use crate::session::types::RgbaImage;

/// Brush radius as a fraction of the source's long edge: the range.
pub const MIN_RADIUS: f32 = 0.004;
pub const MAX_RADIUS: f32 = 0.3;
/// A `[` or `]` press changes the size by this factor.
pub const SIZE_STEP: f32 = 1.2;
/// Screen points the pointer moves before the stroke gets a new point.
pub const POINT_STEP: f32 = 2.0;

/// Size as the panel shows it: 1..=100, even steps being even ratios of the radius.
pub fn size_of(radius: f32) -> f32 {
    brush_size_of(radius, MIN_RADIUS, MAX_RADIUS)
}

pub fn radius_of(size: f32) -> f32 {
    brush_radius_of(size, MIN_RADIUS, MAX_RADIUS)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BurnMode {
    Dodge,
    Burn,
    Erase,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BurnEdit {
    pub mode: BurnMode,
    /// Stops at full coverage, 0.05..=2.
    pub ev: f32,
    pub radius: f32,
    pub feather: f32,
    pub flow: f32,
    /// The stroke being painted, and the point it last grew at.
    pub stroke: Option<(BurnStroke, [f32; 2])>,
    pub overlay: bool,
}

impl Default for BurnEdit {
    fn default() -> Self {
        let s = BurnStroke::default();
        Self {
            mode: BurnMode::Dodge,
            ev: s.ev,
            radius: s.radius,
            feather: s.feather,
            flow: s.flow,
            stroke: None,
            overlay: false,
        }
    }
}

impl BurnEdit {
    /// The tool on the next frame: same brush, nothing being painted.
    pub fn for_next_frame(self) -> Self {
        Self {
            stroke: None,
            ..self
        }
    }

    /// The stroke being painted, while it is.
    pub fn pending(&self) -> Option<&BurnStroke> {
        self.stroke.as_ref().map(|(s, _)| s)
    }

    /// A new stroke at `at` in `mode` (the panel's, or its opposite with Alt).
    pub fn start(&self, at: [f32; 2], mode: BurnMode) -> BurnStroke {
        BurnStroke {
            points: vec![at],
            radius: self.radius,
            feather: self.feather,
            flow: self.flow,
            ev: match mode {
                BurnMode::Dodge => self.ev,
                BurnMode::Burn => -self.ev,
                BurnMode::Erase => 0.0,
            },
            erase: mode == BurnMode::Erase,
        }
    }

    /// `[` and `]`: the brush size.
    pub fn step_size(&mut self, larger: bool) {
        let k = if larger { SIZE_STEP } else { 1.0 / SIZE_STEP };
        self.radius = (self.radius * k).clamp(MIN_RADIUS, MAX_RADIUS);
    }
}

/// The overlay's picture of a dodge & burn map: warm where it dodges, blue where it
/// burns, stronger with more stops.
pub fn burn_overlay_image(map: &[f32], w: usize, h: usize) -> RgbaImage {
    let mut rgba = Vec::with_capacity(map.len() * 4);
    for &v in map {
        let a = ((v.abs() / 1.0).min(1.0) * 150.0) as u8;
        let px: [u8; 4] = if v >= 0.0 {
            [255, 170, 60, a]
        } else {
            [70, 140, 255, a]
        };
        rgba.extend_from_slice(&px);
    }
    RgbaImage {
        width: w,
        height: h,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_makes_dodge_burn_and_erase_strokes() {
        let b = BurnEdit {
            ev: 0.8,
            radius: 0.05,
            feather: 40.0,
            flow: 60.0,
            ..BurnEdit::default()
        };

        let dodge = b.start([0.25, 0.75], BurnMode::Dodge);
        assert_eq!(dodge.points, vec![[0.25, 0.75]]);
        assert_eq!(dodge.radius, b.radius);
        assert_eq!(dodge.feather, b.feather);
        assert_eq!(dodge.flow, b.flow);
        assert_eq!(dodge.ev, b.ev);
        assert!(!dodge.erase);

        let burn = b.start([0.25, 0.75], BurnMode::Burn);
        assert_eq!(burn.points, vec![[0.25, 0.75]]);
        assert_eq!(burn.ev, -b.ev);
        assert!(!burn.erase);

        let erase = b.start([0.25, 0.75], BurnMode::Erase);
        assert_eq!(erase.points, vec![[0.25, 0.75]]);
        assert_eq!(erase.ev, 0.0);
        assert!(erase.erase);
    }

    #[test]
    fn step_size_steps_and_clamps() {
        let mut b = BurnEdit::default();
        let start = b.radius;
        b.step_size(true);
        assert!((b.radius - start * SIZE_STEP).abs() <= start * SIZE_STEP * 1e-6);
        b.step_size(false);
        assert!((b.radius - start).abs() <= start * 1e-6);

        b.radius = MAX_RADIUS;
        b.step_size(true);
        assert_eq!(b.radius, MAX_RADIUS);

        b.radius = MIN_RADIUS;
        b.step_size(false);
        assert_eq!(b.radius, MIN_RADIUS);
    }

    #[test]
    fn burn_overlay_image_pixel_colours() {
        let img = burn_overlay_image(&[0.5, -0.5, 2.0, -2.0, 0.0], 5, 1);
        assert_eq!(img.width, 5);
        assert_eq!(img.height, 1);
        assert_eq!(img.rgba.len(), 5 * 4);
        assert_eq!(&img.rgba[0..4], &[255, 170, 60, 75]);
        assert_eq!(&img.rgba[4..8], &[70, 140, 255, 75]);
        assert_eq!(&img.rgba[8..12], &[255, 170, 60, 150]);
        assert_eq!(&img.rgba[12..16], &[70, 140, 255, 150]);
        assert_eq!(&img.rgba[16..20], &[255, 170, 60, 0]);
    }
}

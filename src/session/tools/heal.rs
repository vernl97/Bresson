//! The spot healing tool's state: the next spot's settings and the selected
//! spot's, an in-progress drag or painted stroke, and building a new spot
//! (its source found on the picture as healed so far).

use super::{CanvasMap, brush_radius_of, brush_size_of};
use crate::engine::decode::SourceImage;
use crate::engine::heal;
use crate::engine::settings::{HealMode, HealSpot};

/// Spot radius as a fraction of the source's long edge: the default and the range.
pub const MIN_RADIUS: f32 = 0.0008;
pub const MAX_RADIUS: f32 = 0.08;
/// A `[` or `]` press changes the size by this factor.
pub const SIZE_STEP: f32 = 1.2;
/// How near the rim (screen points) a drag resizes rather than moves.
pub const RIM_GRAB: f32 = 5.0;
/// A press that wanders less than this (screen points) is a click: one round spot.
pub const CLICK_SLOP: f32 = 4.0;

/// When the spots' circles show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolOverlay {
    Always,
    /// While the pointer is over the picture.
    Auto,
    Selected,
    Never,
}

impl ToolOverlay {
    pub const ALL: [Self; 4] = [Self::Always, Self::Auto, Self::Selected, Self::Never];

    pub fn label(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::Auto => "Auto",
            Self::Selected => "Selected",
            Self::Never => "Never",
        }
    }
}

/// Size as the panel shows it: 1..=100, even steps being even ratios of the radius.
pub fn size_of(radius: f32) -> f32 {
    brush_size_of(radius, MIN_RADIUS, MAX_RADIUS)
}

pub fn radius_of(size: f32) -> f32 {
    brush_radius_of(size, MIN_RADIUS, MAX_RADIUS)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grab {
    Spot,
    Source,
    Rim,
}

#[derive(Clone, Debug)]
pub struct HealDrag {
    pub index: usize,
    pub grab: Grab,
    /// The spot as it stands; committed on release.
    pub spot: HealSpot,
    /// From the pointer to the centre it holds, in screen points.
    pub offset: [f32; 2],
}

/// A stroke being painted.
#[derive(Clone, Debug)]
pub struct HealPaint {
    /// The brush centres, normalised source coordinates.
    pub points: Vec<[f32; 2]>,
    /// Where it was pressed, and the last point added.
    pub start: [f32; 2],
    pub last: [f32; 2],
    /// It went further than a click's wobble.
    pub moved: bool,
}

#[derive(Clone, Debug)]
pub struct HealEdit {
    /// The next spot's settings, and the selected spot's.
    pub radius: f32,
    pub opacity: f32,
    pub mode: HealMode,
    pub selected: Option<usize>,
    pub drag: Option<HealDrag>,
    /// A stroke being painted, committed on release.
    pub paint: Option<HealPaint>,
    /// A panel control is held: applied to the selected spot on release.
    pub pending: bool,
    pub overlay: ToolOverlay,
    pub visualize: bool,
    /// Visualize Spots' sensitivity, 0..=1.
    pub level: f32,
}

impl Default for HealEdit {
    fn default() -> Self {
        let spot = HealSpot::default();
        Self {
            radius: spot.radius,
            opacity: spot.opacity,
            mode: spot.mode,
            selected: None,
            drag: None,
            paint: None,
            pending: false,
            overlay: ToolOverlay::Always,
            visualize: false,
            level: 0.5,
        }
    }
}

impl HealEdit {
    /// The tool on the next frame: same settings, nothing selected.
    pub fn for_next_frame(self) -> Self {
        Self {
            selected: None,
            drag: None,
            paint: None,
            pending: false,
            ..self
        }
    }

    pub fn select(&mut self, n: usize, spot: &HealSpot) {
        self.selected = Some(n);
        self.radius = spot.radius;
        self.opacity = spot.opacity;
        self.mode = spot.mode;
    }

    /// `[` and `]`: the size of the selected spot, and of the next one.
    pub fn step_size(&mut self, larger: bool) -> f32 {
        let k = if larger { SIZE_STEP } else { 1.0 / SIZE_STEP };
        self.radius = (self.radius * k).clamp(MIN_RADIUS, MAX_RADIUS);
        self.radius
    }

    #[cfg(test)]
    pub fn set_visualize(&mut self, on: bool) {
        self.visualize = on;
    }
}

/// A new spot through `points` (one for a round spot, more for a painted
/// stroke), its source found on the picture as healed so far by `existing`.
pub fn build_spot(
    src: &SourceImage,
    existing: &[HealSpot],
    points: &[[f32; 2]],
    h: &HealEdit,
    canvas: &CanvasMap,
) -> Option<HealSpot> {
    let &first = points.first()?;
    let (at, path) = if points.len() > 1 {
        HealSpot::stroke(points)
    } else {
        (first, Vec::new())
    };
    let healed =
        (!existing.is_empty()).then(|| heal::apply(&src.data, src.width, src.height, existing));
    let data = healed.as_deref().unwrap_or(&src.data);
    let from = heal::find_source(data, src.width, src.height, at, &path, h.radius, &|uv| {
        canvas.visible(uv)
    });
    Some(HealSpot {
        at,
        from,
        radius: h.radius,
        mode: h.mode,
        opacity: h.opacity,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() <= b.abs() * 1e-4 + 1e-9
    }

    #[test]
    fn size_and_radius_roundtrip() {
        for radius in [MIN_RADIUS, 0.006, 0.02, MAX_RADIUS] {
            let size = size_of(radius);
            assert!(
                (1.0..=100.0).contains(&size),
                "size {size} for radius {radius}"
            );
            assert!(
                approx(radius_of(size), radius),
                "roundtrip {} -> {size} -> {}",
                radius,
                radius_of(size)
            );
        }
        assert!(approx(size_of(MIN_RADIUS), 1.0));
        assert!(approx(size_of(MAX_RADIUS), 100.0));
        assert!(approx(radius_of(1.0), MIN_RADIUS));
        assert!(approx(radius_of(100.0), MAX_RADIUS));
    }

    #[test]
    fn step_size_steps_and_clamps() {
        let mut h = HealEdit::default();
        let start = h.radius;
        assert!(approx(h.step_size(true), start * SIZE_STEP));
        assert!(approx(h.radius, start * SIZE_STEP));
        assert!(approx(h.step_size(false), start));

        h.radius = MAX_RADIUS;
        assert_eq!(h.step_size(true), MAX_RADIUS);
        assert_eq!(h.radius, MAX_RADIUS);

        h.radius = MIN_RADIUS;
        assert_eq!(h.step_size(false), MIN_RADIUS);
        assert_eq!(h.radius, MIN_RADIUS);
    }

    #[test]
    fn for_next_frame_clears_selection_and_drag_only() {
        let mut h = HealEdit {
            radius: 0.02,
            opacity: 42.0,
            mode: HealMode::Clone,
            overlay: ToolOverlay::Auto,
            visualize: true,
            level: 0.75,
            ..HealEdit::default()
        };
        h.selected = Some(2);
        h.drag = Some(HealDrag {
            index: 2,
            grab: Grab::Spot,
            spot: HealSpot::default(),
            offset: [1.0, 2.0],
        });
        h.paint = Some(HealPaint {
            points: vec![[0.5, 0.5]],
            start: [0.0, 0.0],
            last: [1.0, 1.0],
            moved: true,
        });
        h.pending = true;

        let next = h.for_next_frame();
        assert_eq!(next.selected, None);
        assert!(next.drag.is_none());
        assert!(next.paint.is_none());
        assert!(!next.pending);
        assert!(approx(next.radius, 0.02));
        assert!(approx(next.opacity, 42.0));
        assert_eq!(next.mode, HealMode::Clone);
        assert_eq!(next.overlay, ToolOverlay::Auto);
        assert!(next.visualize);
        assert!(approx(next.level, 0.75));
    }
}

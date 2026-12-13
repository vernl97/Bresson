//! The spot healing tool, laid out like Lightroom's: a Spot Edit panel under the tool
//! strip (Clone / Heal, Size, Opacity, Reset, Close) and a bar under the canvas (Tool
//! Overlay, Visualize Spots, Done). A click heals a speck from the best clean place
//! nearby, and a drag paints a stroke over a hair or a scratch, healed as one spot;
//! the shapes on the canvas move the spot and its source, and a round spot's rim its
//! size. Space-drag pans a zoomed picture. A change only reaches the frame's settings
//! on release, since each one prepares the negative again.

use eframe::egui;

use super::Tool;
use crate::app::NlpApp;
use crate::engine::settings::{HealMode, HealSpot};

mod interact;
mod overlay;
mod place;
mod tools;

pub(super) use overlay::ring;
pub(super) use place::{CanvasMap, SpotMap};

/// Spot radius as a fraction of the source's long edge: the default and the range.
pub(super) const MIN_RADIUS: f32 = 0.0008;
pub(super) const MAX_RADIUS: f32 = 0.08;
/// A `[` or `]` press changes the size by this factor.
pub(super) const SIZE_STEP: f32 = 1.2;
/// How near the rim (screen points) a drag resizes rather than moves.
pub(super) const RIM_GRAB: f32 = 5.0;
/// A press that wanders less than this (screen points) is a click: one round spot.
pub(super) const CLICK_SLOP: f32 = 4.0;

/// When the spots' circles show.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ToolOverlay {
    Always,
    /// While the pointer is over the picture.
    Auto,
    Selected,
    Never,
}

impl ToolOverlay {
    const ALL: [Self; 4] = [Self::Always, Self::Auto, Self::Selected, Self::Never];

    fn label(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::Auto => "Auto",
            Self::Selected => "Selected",
            Self::Never => "Never",
        }
    }
}

/// Logarithmic 1..=100 slider value for a normalized brush radius in `min..=max`.
pub(super) fn brush_size_of(radius: f32, min: f32, max: f32) -> f32 {
    1.0 + 99.0 * (radius / min).ln() / (max / min).ln()
}

pub(super) fn brush_radius_of(size: f32, min: f32, max: f32) -> f32 {
    min * ((size - 1.0) / 99.0 * (max / min).ln()).exp()
}

/// Size as the panel shows it: 1..=100, even steps being even ratios of the radius.
pub(super) fn size_of(radius: f32) -> f32 {
    brush_size_of(radius, MIN_RADIUS, MAX_RADIUS)
}

pub(super) fn radius_of(size: f32) -> f32 {
    brush_radius_of(size, MIN_RADIUS, MAX_RADIUS)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Grab {
    Spot,
    Source,
    Rim,
}

#[derive(Clone)]
pub(super) struct HealDrag {
    index: usize,
    grab: Grab,
    /// The spot as it stands; committed on release.
    spot: HealSpot,
    /// From the pointer to the centre it holds, in screen points.
    offset: egui::Vec2,
}

/// A stroke being painted.
#[derive(Clone)]
pub(super) struct HealPaint {
    /// The brush centres, normalised source coordinates.
    points: Vec<[f32; 2]>,
    /// Where it was pressed, and the last point added, on screen.
    start: egui::Pos2,
    last: egui::Pos2,
    /// It went further than a click's wobble.
    moved: bool,
}

#[derive(Clone)]
pub(crate) struct HealEdit {
    /// The next spot's settings, and the selected spot's.
    radius: f32,
    opacity: f32,
    mode: HealMode,
    selected: Option<usize>,
    drag: Option<HealDrag>,
    /// A stroke being painted, committed on release.
    paint: Option<HealPaint>,
    /// A panel control is held: applied to the selected spot on release.
    pending: bool,
    overlay: ToolOverlay,
    visualize: bool,
    /// Visualize Spots' sensitivity, 0..=1.
    level: f32,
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
    pub(super) fn for_next_frame(self) -> Self {
        Self {
            selected: None,
            drag: None,
            paint: None,
            pending: false,
            ..self
        }
    }

    fn select(&mut self, n: usize, spot: &HealSpot) {
        self.selected = Some(n);
        self.radius = spot.radius;
        self.opacity = spot.opacity;
        self.mode = spot.mode;
    }

    #[cfg(test)]
    pub(crate) fn set_visualize(&mut self, on: bool) {
        self.visualize = on;
    }
}

impl NlpApp {
    fn edit_spots(&mut self, i: usize, edit: impl FnOnce(&mut Vec<HealSpot>)) {
        let before = self.session.frames[i].sc.settings.clone();
        let mut s = before.clone();
        edit(&mut s.heal);
        if self.session.apply_editor_change(i, &before, s) {
            self.editor.preview.dirty = true;
        }
    }
}

//! Heal spots and dodge & burn brush strokes: per-frame edits in source
//! coordinates, stored on [`Settings`](super::Settings).

use serde::{Deserialize, Serialize};

/// How a spot uses its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HealMode {
    /// A plain copy of the source, its tone and colour included.
    Clone,
    /// The source's texture, matched to the tone and colour around the spot.
    #[default]
    Heal,
}

/// One healed spot, in the source image before any geometry: `at` and `from` are
/// normalised to its width and height, `radius` to its long edge. So a spot keeps its
/// place through rotation and cropping, and at any decode size. A painted spot is a
/// brush stroke: `path` holds its points as offsets from `at`, and the whole stroke is
/// copied from the same offset, `from - at`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HealSpot {
    /// The defect's centre; for a stroke, the middle of its points' bounds.
    pub at: [f32; 2],
    /// The centre of the area copied over it.
    pub from: [f32; 2],
    pub radius: f32,
    pub mode: HealMode,
    /// 0..=100 %
    pub opacity: f32,
    /// A painted stroke's points, relative to `at`; empty for a round spot.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[f32; 2]>,
}

impl HealSpot {
    /// The brush centres, normalised: just `at` for a round spot.
    pub fn points(&self) -> Vec<[f32; 2]> {
        if self.path.is_empty() {
            vec![self.at]
        } else {
            self.path
                .iter()
                .map(|o| [self.at[0] + o[0], self.at[1] + o[1]])
                .collect()
        }
    }

    /// A stroke through `points` (normalised): `at` the middle of their bounds.
    pub fn stroke(points: &[[f32; 2]]) -> ([f32; 2], Vec<[f32; 2]>) {
        assert!(
            !points.is_empty(),
            "HealSpot::stroke needs at least one point"
        );
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in points {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let at = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let path = points
            .iter()
            .map(|p| [p[0] - at[0], p[1] - at[1]])
            .collect();
        (at, path)
    }
}

impl Default for HealSpot {
    fn default() -> Self {
        Self {
            at: [0.5; 2],
            from: [0.5; 2],
            radius: 0.006,
            mode: HealMode::Heal,
            opacity: 100.0,
            path: Vec::new(),
        }
    }
}

/// One dodge & burn brush stroke, in the source image before any geometry like a
/// [`HealSpot`]: `points` normalised to its width and height, `radius` to its long edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BurnStroke {
    /// The brush centre's path; a single point is one dab.
    pub points: Vec<[f32; 2]>,
    pub radius: f32,
    /// 0..=100: share of the radius that fades out.
    pub feather: f32,
    /// 1..=100: how much one dab covers; overlapping dabs build up to full.
    pub flow: f32,
    /// Print time in stops where the stroke covers fully: + dodges (lighter),
    /// − burns, as `print_exposure`.
    pub ev: f32,
    /// Takes away the strokes before it instead of adding exposure.
    pub erase: bool,
}

impl Default for BurnStroke {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            radius: 0.03,
            feather: 50.0,
            flow: 50.0,
            ev: 0.5,
            erase: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stroke_centres_on_the_bounds_middle() {
        let (at, path) = HealSpot::stroke(&[[0.0, 0.0], [1.0, 0.5], [0.5, 1.0]]);
        assert_eq!(at, [0.5, 0.5]);
        assert_eq!(path, vec![[-0.5, -0.5], [0.5, 0.0], [0.0, 0.5]]);
    }

    #[test]
    #[should_panic(expected = "at least one point")]
    fn stroke_rejects_empty_points() {
        let _ = HealSpot::stroke(&[]);
    }
}

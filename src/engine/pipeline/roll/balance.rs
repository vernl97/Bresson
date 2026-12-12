use serde::{Deserialize, Serialize};

use super::super::analyze::bow_for;
use crate::engine::curve::{ChannelLevels, Levels};

/// A roll's colour balance: every channel's density on the roll's neutral
/// axis, `D_c = offset_c + slope_c · D_green + bend_c · (D_green − pivot)²`.
/// The slopes and bends are the film's (its layers' H&D gamma ratios and
/// crossover), the offsets the roll's filtration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RollBalance {
    pub slope: [f64; 3],
    pub offset: [f64; 3],
    #[serde(default)]
    pub bend: [f64; 3],
    /// Green density the bends are centred on.
    #[serde(default)]
    pub pivot: f64,
    /// How far from the pivot (D of green) the bends were measured; they
    /// level off beyond. `None` follows them everywhere.
    #[serde(default)]
    pub reach: Option<f64>,
}

impl RollBalance {
    /// The bend's departure at green `g`; it levels off beyond its reach
    /// rather than growing without the frames to show it.
    fn bent(&self, c: usize, g: f64) -> f64 {
        let r = self.reach.unwrap_or(f64::INFINITY);
        self.bend[c] * (g - self.pivot).clamp(-r, r).powi(2)
    }

    fn at(&self, c: usize, g: f64) -> f64 {
        self.offset[c] + self.slope[c] * g + self.bent(c, g)
    }

    /// Offsets that put the axis through the grey `point`.
    pub(super) fn through(&self, point: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|c| point[c] - self.slope[c] * point[1] - self.bent(c, point[1]))
    }

    /// Levels for green levels `g`, red and blue on the roll's axis.
    pub(crate) fn levels(&self, g: ChannelLevels) -> Levels {
        std::array::from_fn(|c| {
            let (lo, hi) = (
                self.at(c, g.lo),
                self.at(c, g.hi).max(self.at(c, g.lo) + 0.05),
            );
            ChannelLevels {
                lo,
                hi,
                mid: self.at(c, g.mid),
                bow: bow_for(self.bend[c], g.hi - g.lo, hi - lo),
            }
        })
    }

    /// The same balance for a scan `d` denser in every channel.
    pub(super) fn shifted(&self, d: f64) -> Self {
        Self {
            offset: std::array::from_fn(|c| self.offset[c] + d * (1.0 - self.slope[c])),
            pivot: self.pivot + d,
            ..*self
        }
    }
}

//! Per-channel density ranges and the neutral curve over them, plus the
//! auto midtone gamma derived from the three channels.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelLevels {
    /// Shadow end: the thinnest image density, printed black.
    pub lo: f64,
    /// Highlight end: the densest image density, printed white.
    pub hi: f64,
    /// Median image density (sets the auto midtone placement).
    pub mid: f64,
    /// Bow of the channel's neutral curve against green (crossover): a grey
    /// at normalised green `x` has this channel's density at
    /// `lo + (hi − lo) · ((1 + bow) · x − bow · x²)`. 0 is a straight axis.
    #[serde(default)]
    pub bow: f64,
}

/// Largest bow: keeps the neutral curve monotone with slope ≥ ½ of the
/// straight line's at either end.
pub const MAX_BOW: f64 = 0.5;

impl ChannelLevels {
    /// Normalised density of a negative (0 = `lo` … 1 = `hi`) along the
    /// channel's neutral curve, so a grey has the same value in every
    /// channel. Straight beyond the ends, with the curve's end slopes.
    pub fn normalise(&self, d: f64) -> f64 {
        let y = (d - self.lo) / (self.hi - self.lo).max(1e-6);
        let q = self.bow.clamp(-MAX_BOW, MAX_BOW);
        if q.abs() < 1e-9 {
            y
        } else if y <= 0.0 {
            y / (1.0 + q)
        } else if y >= 1.0 {
            1.0 + (y - 1.0) / (1.0 - q)
        } else {
            // Root of q·x² − (1 + q)·x + y = 0 in 0..1.
            let b = 1.0 + q;
            2.0 * y / (b + (b * b - 4.0 * q * y).max(0.0).sqrt())
        }
    }

    /// Density at normalised `x` (the inverse of [`Self::normalise`]).
    pub fn density(&self, x: f64) -> f64 {
        let q = self.bow.clamp(-MAX_BOW, MAX_BOW);
        let y = if x <= 0.0 {
            x * (1.0 + q)
        } else if x >= 1.0 {
            1.0 + (x - 1.0) * (1.0 - q)
        } else {
            (1.0 + q) * x - q * x * x
        };
        self.lo + (self.hi - self.lo) * y
    }
}

pub type Levels = [ChannelLevels; 3];

/// Auto midtone gamma: moves the mean normalised median density towards
/// 0.5. Bright (high-key) frames may come down further than dark ones go
/// up, like a lab printer exposing for the frame's average density.
pub fn auto_gamma(l: &Levels) -> f64 {
    let m: f64 = (0..3).map(|c| l[c].normalise(l[c].mid)).sum::<f64>() / 3.0;
    if !(m > 0.0 && m < 1.0) {
        return 1.0;
    }
    (0.5f64.ln() / m.ln()).clamp(0.8, 1.6)
}

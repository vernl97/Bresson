//! Negative preparation (scan → density), analysis and rendering.

use serde::{Deserialize, Serialize};

use super::color;
use super::curve::Levels;
use super::decode;
use super::settings::AnalysisKey;
use super::skin::SkinTone;

/// Long edge of the analysis rendition.
pub const ANALYSIS_SIZE: usize = 600;
/// Film base is mapped to this linear level after neutralisation.
const BASE_LEVEL: f32 = 0.97;
/// Base saturation in density. Crosstalk correction followed by per-channel
/// tone curves as steep as the plugin's profiles prints about 20 % more
/// chroma than the scene had; this brings the chart's colours back to their
/// true chroma (ratio 1.04, the plugin prints 0.96) and gives the lowest
/// colour error against them.
const DENSITY_SATURATION: f32 = 0.85;
/// Channel weights for monochrome density and for saturation in density.
pub(crate) const DENSITY_WEIGHTS: [f32; 3] = [0.30, 0.55, 0.15];

/// Residual unwanted absorption of C-41 dyes after the masking couplers, as
/// a camera sees it: measured density per unit of dye (rows R/G/B channel,
/// columns C/M/Y dye). Mostly the magenta dye's blue absorption and the
/// cyan dye's green absorption.
const C41_CROSSTALK: color::Mat3 = [[1.00, 0.06, 0.02], [0.10, 1.00, 0.05], [0.04, 0.15, 1.00]];

/// The prepared negative: per-channel density above the film base
/// (`log10(base / transmittance)`), dye crosstalk removed. Not clamped:
/// anything thinner than the base is negative.
#[derive(Clone)]
pub struct Negative {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
    /// Dodge & burn: print time in stops per pixel ([`burn::exposure_map`]),
    /// when the frame has strokes. The analysis never sees it.
    pub local: Option<Vec<f32>>,
}

impl Negative {
    pub fn new(width: usize, height: usize, data: Vec<[f32; 3]>) -> Self {
        let expected = width
            .checked_mul(height)
            .expect("Negative::new: width * height overflows usize");
        assert_eq!(
            data.len(),
            expected,
            "Negative::new: {}x{} frame needs {expected} pixels, got {}",
            width,
            height,
            data.len()
        );
        Self {
            width,
            height,
            data,
            local: None,
        }
    }

    /// A copy no longer than `long` pixels, its dodge & burn map with it.
    pub fn downscaled(&self, long: usize) -> Self {
        let (data, w, h) = decode::downscale(&self.data, self.width, self.height, long);
        let local = self.local.as_ref().map(|m| {
            let packed: Vec<[f32; 3]> = m.iter().map(|&v| [v, 0.0, 0.0]).collect();
            let (d, _, _) = decode::downscale(&packed, self.width, self.height, long);
            d.into_iter().map(|p| p[0]).collect()
        });
        Self {
            width: w,
            height: h,
            data,
            local,
        }
    }
}

/// Auto white-balance candidates as (temp, tint) in CC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct AutoWb {
    pub neutral: (f32, f32),
    pub warm: (f32, f32),
    pub cool: (f32, f32),
    pub avg: (f32, f32),
    /// Grey density the neutral balance prints grey; roll analysis averages it.
    #[serde(default)]
    pub grey: [f64; 3],
    /// Mean density of all image pixels.
    #[serde(default)]
    pub mean: [f64; 3],
    /// 0..1: how much near-neutral content, across how many tones, the
    /// neutral estimate rests on.
    #[serde(default)]
    pub confidence: f32,
}

/// Per-frame result of "Convert".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    pub levels: Levels,
    pub auto_wb: AutoWb,
    /// Film base colour (source space) used for neutralisation.
    pub base: [f32; 3],
    pub key: AnalysisKey,
    /// Exposure value of the capture, when the EXIF has it.
    #[serde(default)]
    pub ev: Option<f64>,
    /// The neutral axis the levels were fitted to, when the frame had one.
    #[serde(default)]
    pub axis: Option<NeutralAxis>,
    /// The skin the midtone key was moved towards, when the frame had any.
    #[serde(default)]
    pub skin: Option<SkinTone>,
}

mod analyze;
mod prepare;
mod render;
mod roll;
#[cfg(test)]
mod tests;

pub use analyze::{NeutralAxis, analyze, wb_for_mode};
#[cfg(test)]
pub use analyze::{analysis_buffer, edit_only_levels, levels_from_buffer};
pub use prepare::{
    attach_local, auto_base, base_at_exposure, denoise_chroma, detect_source, prepare_density,
    prepare_negative, resolve_base, resolve_base_with, roll_base,
};
pub use render::Renderer;
#[cfg(test)]
pub use roll::{LOW_CONFIDENCE, RollAggregate, exposure_value};
pub use roll::{
    RollBalance, aggregate_roll, auto_wb_for, common_ev, ev_spread, frame_ev, levels_for,
};
pub(crate) use roll::{common_ev_values, ev_spread_values};

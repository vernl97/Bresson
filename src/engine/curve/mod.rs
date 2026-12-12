//! The print engine: turns film density into a positive the way an enlarger
//! prints a negative onto paper.
//!
//! The input is per-channel density above the film base (`pipeline::Negative`).
//! Each channel's analysed density range ([`ChannelLevels`]) is normalised to
//! 0 (deepest shadow, printed black) … 1 (brightest highlight, printed white).
//! Normalising every channel to its own range matches the layers' different
//! H&D slopes, so neutrals stay neutral from shadows to highlights. Tone and
//! colour controls shape the normalised density. It then becomes a paper log
//! exposure (plus printing filtration and print time), and the tone profile
//! (the plugin's, measured) gives the printed value.
//!
//! Every channel is a pure function of its own density, so the whole engine
//! bakes into one density-indexed lookup table per channel ([`CurveLut`]).

use super::settings::Settings;
use crate::engine::curve::levels::ChannelCurve;

mod levels;
mod lut;
mod profiles;

#[cfg(test)]
mod tests;

pub use levels::{
    CC, ChannelLevels, LUT_DMAX, LUT_DMIN, LUT_SIZE, Levels, MAX_BOW, PAPER_RANGE,
    PRINT_TONE_PER_STOP,
};
pub use lut::CurveLut;

/// The colour picker: white balance (temp, tint) that prints the sampled
/// density `d` neutral. With equal paper exposure in all three channels
/// the print is grey, so temp and tint are the blue and green exposure
/// differences from red, in CC.
pub fn eyedropper_wb(d: [f64; 3], l: &Levels, s: &Settings) -> Result<(f32, f32), &'static str> {
    let s = Settings {
        wb_temp: 0.0,
        wb_tint: 0.0,
        ..s.clone()
    };
    let cc: [ChannelCurve; 3] = std::array::from_fn(|c| ChannelCurve::new(l, &s, c));
    let x: [f64; 3] = std::array::from_fn(|c| cc[c].tone(d[c]));
    if x.iter().any(|v| *v > 0.97) {
        return Err(
            "The area you've selected is too bright. Please try something closer to neutral grey.",
        );
    }
    if x.iter().any(|v| *v < 0.03) {
        return Err(
            "The area you've selected is too dark. Please try something closer to neutral grey.",
        );
    }
    let u: [f64; 3] = std::array::from_fn(|c| cc[c].exposure(d[c]));
    Ok((((u[0] - u[2]) / CC) as f32, ((u[0] - u[1]) / CC) as f32))
}

/// Temp / tint (CC) that bring normalised channel values `x` to neutral.
pub fn balance_wb(x: [f64; 3]) -> (f32, f32) {
    let u = x.map(|v| (1.0 - v) * PAPER_RANGE);
    (((u[0] - u[2]) / CC) as f32, ((u[0] - u[1]) / CC) as f32)
}

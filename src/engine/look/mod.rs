//! Post-inversion "look" stage (Natural / Frontier / Crystal / Pakon) with
//! amount and saturation, plus sharpening.
//!
//! The looks are native data (`assets/looks.json`, built into the binary),
//! measured from the Negative Lab Pro v2.3 enhanced looks the plugin
//! applied: per channel a grey curve, and a hue / saturation / value map
//! like a DNG profile's look table (hue shift, saturation scale and value
//! shift at 24 hues × 5 saturations × 8 values). On colours sampled across
//! the gamut, including hues left out of the fit, they reproduce the
//! plugin's looks to a mean of 2–4.5 and a 95th percentile of 6–14 (RGB
//! distance out of 255), where leaving the look out is 15–26 / 47–70 off.
//!
//! `data` holds the measured tables and the prepared [`Look`]; `filters` the
//! spatial passes (Gaussian blur, grain-aware sharpening).

mod data;
mod filters;

#[cfg(test)]
mod tests;

// The re-exports below keep the module's public surface (`engine::look::…`):
// not every one is used again inside the crate.
#[allow(unused_imports)]
pub use data::{LOOK_GRID, Look, LookTables, skin_kept};
#[allow(unused_imports)]
pub use filters::{gaussian_blur_1, gaussian_blur_3, sharpen};

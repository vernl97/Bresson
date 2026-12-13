//! The HDR gain table over the profile's print tones.

use crate::engine::color;

use super::super::levels::{PROFILE_XMAX, PROFILE_XMIN};
use super::{HDR_HEADROOM, HDR_KNEE, monotonic};

/// Linear-light gain from the SDR print to its HDR rendition, per entry of
/// the profile table `sdr` (encoded values by `profile_x`). The HDR print
/// follows the SDR up to [`HDR_KNEE`]; above it, it carries on at the knee's
/// slope in stops instead of easing into paper white (the negative's
/// straight line instead of the paper's shoulder), rolled off smoothly
/// (tanh, so the slope is kept at the knee) to [`HDR_HEADROOM`] above
/// white. The gain is 1 below the knee, never below 1, and never falls.
pub fn hdr_gain(sdr: &[f32]) -> Vec<f32> {
    let n = sdr.len();
    let mut gain = vec![1.0f32; n];
    let Some(k) = sdr.iter().position(|&v| v >= HDR_KNEE).filter(|&k| k >= 16) else {
        return gain;
    };
    let lin = |v: f32| color::srgb_decode(v.clamp(0.0, 1.0)).max(1e-6);
    let dx = (PROFILE_XMAX - PROFILE_XMIN) as f32 / (n - 1) as f32;
    // Stops per unit of print tone just below the knee.
    let slope = (lin(sdr[k]) / lin(sdr[k - 16])).log2() / (16.0 * dx);
    let base = lin(sdr[k]);
    let cap = (2f32.powf(HDR_HEADROOM) / base).log2();
    for i in k..n {
        let u = slope * (i - k) as f32 * dx;
        let hdr = base * 2f32.powf(cap * (u / cap).tanh());
        gain[i] = (hdr / lin(sdr[i])).max(1.0);
    }
    monotonic(&mut gain);
    gain
}

//! Chroma noise reduction on the prepared negative.
//!
//! Film grain and sensor noise put blotches of colour into flat areas, worst
//! in thin shadows. The density is split into luma (the weighted sum the
//! monochrome model uses) and two colour differences (R − G, B − G). Only the
//! colour differences are smoothed, with a guided filter (He, Sun & Tang,
//! 2010) that takes luma as its guide: in a flat area the colour becomes its
//! local mean, and across a luma edge it follows the edge, so colour does not
//! bleed from one object into the next. Luma is rebuilt exactly as it was, so
//! grain and detail keep their sharpness.
//!
//! The radius is set in full-resolution pixels and scaled to the buffer, so
//! a downscaled preview smooths the same share of the picture as the export.
//! It stays fractional (the box's outermost taps weighted by the fraction),
//! so a small preview follows the slider smoothly instead of in whole-pixel
//! steps.
//!
//! The two box passes are fused around a band of rows: the guide statistics
//! are built row by row straight into the horizontal pass, the filter
//! coefficients (`a`, `b`) are computed from the vertically blurred
//! statistics as that row is consumed, and the smoothed colour is written
//! back where the row is read. Only the horizontal results for one band (plus
//! the halo the vertical pass reaches into) are alive at a time, and the halo
//! rows a band shares with the next are carried across instead of blurred
//! twice, so a 16 MP frame keeps a few megabytes of scratch instead of six
//! full-frame arrays. The arithmetic and its per-element order are unchanged.

use super::pipeline::{DENSITY_WEIGHTS, Negative};

mod box_blur;
mod guided;
#[cfg(target_arch = "aarch64")]
mod simd;
#[cfg(test)]
mod tests;

use box_blur::BoxBlur;
use guided::blur_guided;

/// Box radius in full-resolution pixels at 0 and at 100.
const RADIUS_MIN: f32 = 1.0;
const RADIUS_MAX: f32 = 8.0;
/// Luma step (D) the filter counts as an edge, at 0 and at 100: larger
/// amounts smooth colour across fainter luma detail.
const EDGE_MIN: f32 = 0.03;
const EDGE_MAX: f32 = 0.06;
/// Buffer radius below which the filter is skipped: its effect is
/// negligible there (it vanishes as the radius goes to 0).
const RADIUS_SKIP: f32 = 0.05;
/// Amount up to which the filtered colour fades in (at the smallest radii);
/// above it the radius grows.
const FADE_IN: f32 = 25.0;
/// Scratch the banded passes aim for, in bytes (two multi-channel row bands).
/// Measured on a 16 MP frame: shrinking this to 4 MiB (the vertical pass's
/// working set then fits L2) costs 12-30 %, because the extra bands pay for
/// more halo carry and setup than the cache saves; 16 MiB stays fastest.
const BAND_BYTES: usize = 16 << 20;
/// Fewest rows in a band, however narrow the picture.
const BAND_MIN: usize = 16;
/// Most rows in a band: beyond this the halo reload costs more than the
/// cache saves.
const BAND_MAX: usize = 512;

/// Smooth the colour noise of `neg` by `amount` (0..=100). `scale` is the
/// buffer's size relative to full resolution (1 = full size).
pub fn chroma(neg: &mut Negative, amount: f32, scale: f32) {
    let (w, h) = (neg.width, neg.height);
    let Some((b, eps, mix)) = filter_params(amount, scale, w, h) else {
        return;
    };
    blur_guided(neg, b, eps, mix, DENSITY_WEIGHTS, band_rows(w, h, b.outer));
}

/// The box, its regularisation and the fade-in mix for `amount` on a buffer
/// `scale` of full resolution; `None` when the filter does nothing there.
fn filter_params(amount: f32, scale: f32, w: usize, h: usize) -> Option<(BoxBlur, f32, f32)> {
    let t = (amount / 100.0).clamp(0.0, 1.0);
    if t <= 0.0 || w == 0 || h == 0 {
        return None;
    }
    let r = ((RADIUS_MIN + (RADIUS_MAX - RADIUS_MIN) * t) * scale).min((w.max(h) / 2) as f32);
    if r.is_nan() || r < RADIUS_SKIP {
        return None;
    }
    let edge = EDGE_MIN + (EDGE_MAX - EDGE_MIN) * t;
    Some((BoxBlur::new(r), edge * edge, (amount / FADE_IN).min(1.0)))
}

/// Rows per band: the two row bands stay near `BAND_BYTES`, and a band is
/// wide enough that the halo reload is a small share of it.
fn band_rows(w: usize, h: usize, outer: usize) -> usize {
    (BAND_BYTES / (40 * w))
        .min(BAND_MAX)
        .max(BAND_MIN.max(4 * outer + 16))
        .min(h)
}

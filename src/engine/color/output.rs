//! Output-space transforms and gamut compression for exports.

use super::*;

/// Linear MelissaRGB → linear output space matrix + encoder.
pub fn output_transform(space: super::super::settings::OutputSpace) -> OutputTransform {
    use super::super::settings::OutputSpace::*;
    match space {
        Srgb => (to_f32(&rgb_to_rgb(&MELISSA, &SRGB)), srgb_encode),
        AdobeRgb => (to_f32(&rgb_to_rgb(&MELISSA, &ADOBE_RGB)), |v| {
            v.max(0.0).powf(1.0 / ADOBE_GAMMA)
        }),
        ProPhoto => (to_f32(&rgb_to_rgb(&MELISSA, &PROPHOTO)), prophoto_encode),
    }
}

/// Luminance weights of an output space's linear RGB (the Y row of its
/// RGB → XYZ matrix), for [`compress_gamut`].
pub fn output_luma(space: super::super::settings::OutputSpace) -> [f32; 3] {
    use super::super::settings::OutputSpace::*;
    let p = match space {
        Srgb => &SRGB,
        AdobeRgb => &ADOBE_RGB,
        ProPhoto => &PROPHOTO,
    };
    let y = rgb_to_xyz(p)[1];
    [y[0] as f32, y[1] as f32, y[2] as f32]
}

/// Where gamut compression starts, as a share of the distance from grey to
/// the gamut boundary.
pub const GAMUT_KNEE: f32 = 0.8;

/// Soft gamut compression of linear output RGB. Each colour is moved
/// towards the grey of its own luminance (so hue and lightness are kept),
/// and only when its chroma is past [`GAMUT_KNEE`] of the way to the gamut
/// boundary in its direction; beyond that the remaining distance is eased
/// in so nothing reaches the boundary. Hard per-channel clipping instead
/// flattens saturated colours and turns their hue (red towards orange).
#[inline(always)]
pub fn compress_gamut(o: [f32; 3], luma: [f32; 3]) -> [f32; 3] {
    let g = (o[0] * luma[0] + o[1] * luma[1] + o[2] * luma[2]).clamp(0.0, 1.0);
    let mn = o[0].min(o[1]).min(o[2]);
    let mx = o[0].max(o[1]).max(o[2]);
    // Fast path: everything is within the knee of the boundary (with a
    // margin against the g == 0 / g == 1 division guards), so no division
    // is needed at all. Over 95 % of pixels take it.
    if (1e-6..=1.0 - 1e-6).contains(&g)
        && mn >= g * (1.0 - GAMUT_KNEE)
        && mx <= g + (1.0 - g) * GAMUT_KNEE
    {
        return o;
    }
    // Distance to the boundary along the grey axis, 1 = on it: the smallest
    // channel is the furthest below `g`, the largest the furthest above.
    let mut d = 0.0f32;
    if mn < g {
        d = d.max((g - mn) / g.max(1e-6));
    }
    if mx > g {
        d = d.max((mx - g) / (1.0 - g).max(1e-6));
    }
    if d <= GAMUT_KNEE {
        return o;
    }
    let x = (d - GAMUT_KNEE) / (1.0 - GAMUT_KNEE);
    let k = (GAMUT_KNEE + (1.0 - GAMUT_KNEE) * x / (1.0 + x)) / d;
    o.map(|v| g + (v - g) * k)
}

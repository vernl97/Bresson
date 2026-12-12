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
#[inline]
pub fn compress_gamut(o: [f32; 3], luma: [f32; 3]) -> [f32; 3] {
    let g = (o[0] * luma[0] + o[1] * luma[1] + o[2] * luma[2]).clamp(0.0, 1.0);
    // Distance to the boundary, 1 = on it.
    let mut d = 0.0f32;
    for v in o {
        if v < g {
            d = d.max((g - v) / g.max(1e-6));
        } else if v > g {
            d = d.max((v - g) / (1.0 - g).max(1e-6));
        }
    }
    if d <= GAMUT_KNEE {
        return o;
    }
    let x = (d - GAMUT_KNEE) / (1.0 - GAMUT_KNEE);
    let k = (GAMUT_KNEE + (1.0 - GAMUT_KNEE) * x / (1.0 + x)) / d;
    o.map(|v| g + (v - g) * k)
}

//! Test-only chart quality metrics.

use super::color::{self, D50, PROPHOTO, SRGB};
use super::{Chart, reflectance};

/// Quality of a converted chart.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub struct ChartMetrics {
    /// Mean CIEDE2000 of the 18 colour patches with lightness matched, i.e.
    /// hue and saturation error independent of the tone curve.
    pub color_de: f64,
    /// Mean CIEDE2000 of the 18 colour patches against what a perfect film
    /// would print through the same tone curve: the reference reflectance
    /// of each channel mapped through that channel's measured grey curve.
    /// Isolates the colour errors of the negative process (crosstalk,
    /// crossover, balance) from the choice of tone curve.
    pub tone_matched_de: f64,
    /// Mean CIEDE2000 of all 24 patches.
    pub full_de: f64,
    /// Mean chroma (C*ab) of the neutral patches and ramp.
    pub neutral_cast: f64,
    /// Largest chroma of a neutral patch or ramp step.
    pub neutral_cast_max: f64,
}

/// Mean linear ProPhoto colour of each patch from encoded sRGB output pixels.
#[cfg(test)]
fn patch_rgb(chart: &Chart, srgb: &[[f32; 3]]) -> Vec<[f64; 3]> {
    let to_pp = color::rgb_to_rgb(&SRGB, &PROPHOTO);
    chart
        .patches
        .iter()
        .map(|p| {
            let mut m = [0.0f64; 3];
            for &i in &p.pixels {
                for c in 0..3 {
                    m[c] += color::srgb_decode(srgb[i][c].clamp(0.0, 1.0)) as f64;
                }
            }
            color::mat_vec(&to_pp, m.map(|v| v / p.pixels.len().max(1) as f64))
        })
        .collect()
}

/// CIELAB D50 of each patch from encoded sRGB output pixels.
#[cfg(test)]
pub fn patch_lab(chart: &Chart, srgb: &[[f32; 3]]) -> Vec<[f64; 3]> {
    patch_rgb(chart, srgb)
        .into_iter()
        .map(|m| color::rgb_to_lab(&PROPHOTO, m))
        .collect()
}

/// Piecewise linear interpolation through sorted `(x, y)` points,
/// continuing the end segments outside them.
#[cfg(test)]
fn interp(pts: &[(f64, f64)], x: f64) -> f64 {
    let i = pts
        .windows(2)
        .position(|w| x <= w[1].0)
        .unwrap_or(pts.len() - 2);
    let ((x0, y0), (x1, y1)) = (pts[i], pts[i + 1]);
    if (x1 - x0).abs() < 1e-12 {
        return y0;
    }
    y0 + (y1 - y0) * (x - x0) / (x1 - x0)
}

/// Colour error against a perfect film printed with the same curves.
#[cfg(test)]
fn tone_matched(chart: &Chart, rgb: &[[f64; 3]]) -> f64 {
    let to_srgb = color::rgb_to_rgb(&PROPHOTO, &SRGB);
    let to_pp = color::rgb_to_rgb(&SRGB, &PROPHOTO);
    // Each channel's grey curve: log reflectance → encoded output.
    let curves: [Vec<(f64, f64)>; 3] = std::array::from_fn(|c| {
        let mut pts: Vec<(f64, f64)> = chart
            .patches
            .iter()
            .zip(rgb)
            .filter(|(p, _)| p.neutral)
            .map(|(p, o)| {
                let y = color::lab_to_xyz(p.lab, D50)[1];
                (y.log10(), color::srgb_encode(o[c].max(0.0) as f32) as f64)
            })
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        pts
    });
    let mut sum = 0.0;
    for (p, o) in chart.patches.iter().zip(rgb).take(18) {
        let r = reflectance(p.lab);
        let ideal: [f64; 3] = std::array::from_fn(|c| {
            let e = interp(&curves[c], r[c].log10()).clamp(0.0, 1.0);
            color::srgb_decode(e as f32) as f64
        });
        // Map into the sRGB output gamut like the rendered patch.
        let luma = color::output_luma(crate::engine::settings::OutputSpace::Srgb);
        let srgb = color::mat_vec(&to_srgb, ideal).map(|v| v as f32);
        let ideal = color::mat_vec(
            &to_pp,
            color::compress_gamut(srgb, luma).map(|v| v.clamp(0.0, 1.0) as f64),
        );
        sum += color::delta_e2000(
            color::rgb_to_lab(&PROPHOTO, ideal),
            color::rgb_to_lab(&PROPHOTO, *o),
        );
    }
    sum / 18.0
}

/// CIEDE2000 between two colours ignoring their lightness difference.
#[cfg(test)]
pub fn color_de(a: [f64; 3], b: [f64; 3]) -> f64 {
    color::delta_e2000(a, [a[0], b[1], b[2]])
}

#[cfg(test)]
pub fn measure(chart: &Chart, srgb: &[[f32; 3]]) -> ChartMetrics {
    let rgb = patch_rgb(chart, srgb);
    let labs: Vec<[f64; 3]> = rgb
        .iter()
        .map(|m| color::rgb_to_lab(&PROPHOTO, *m))
        .collect();
    let mut color_sum = 0.0;
    let mut full_sum = 0.0;
    let (mut cast_sum, mut cast_max, mut n_neutral) = (0.0f64, 0.0f64, 0usize);
    for (i, (p, lab)) in chart.patches.iter().zip(&labs).enumerate() {
        if i < 18 {
            color_sum += color_de(p.lab, *lab);
        }
        if i < 24 {
            full_sum += color::delta_e2000(p.lab, *lab);
        }
        if p.neutral {
            let c = lab[1].hypot(lab[2]);
            cast_sum += c;
            cast_max = cast_max.max(c);
            n_neutral += 1;
        }
    }
    ChartMetrics {
        color_de: color_sum / 18.0,
        tone_matched_de: tone_matched(chart, &rgb),
        full_de: full_sum / 24.0,
        neutral_cast: cast_sum / n_neutral as f64,
        neutral_cast_max: cast_max,
    }
}

/// Mean and largest chroma (C*ab) of a chart's neutral patches.
#[cfg(test)]
pub fn neutral_cast(chart: &Chart, srgb: &[[f32; 3]]) -> (f64, f64) {
    let labs = patch_lab(chart, srgb);
    let c: Vec<f64> = chart
        .patches
        .iter()
        .zip(&labs)
        .filter(|(p, _)| p.neutral)
        .map(|(_, l)| l[1].hypot(l[2]))
        .collect();
    (
        c.iter().sum::<f64>() / c.len() as f64,
        c.iter().fold(0.0, |a, &b| a.max(b)),
    )
}

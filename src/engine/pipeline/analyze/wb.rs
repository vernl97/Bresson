use super::super::{AutoWb, Negative};
use super::axis::NeutralAxis;
use crate::engine::curve::{self, ChannelLevels, Levels};
use crate::engine::presets;
use crate::engine::settings::{ImageType, WbMode};

/// Normalised density (0 prints black … 1 prints white).
pub(super) fn normalised(l: &Levels, t: ImageType, c: usize, d: f64) -> f64 {
    let x = l[c].normalise(d);
    if t == ImageType::Positive { 1.0 - x } else { x }
}

/// Mean density of the image pixels (gray world), and of the pixels that
/// are near-neutral under `l`.
fn image_means(buf: &Negative, l: &Levels, t: ImageType) -> ([f64; 3], Option<[f64; 3]>) {
    use rayon::prelude::*;
    // (sums, count) for all image pixels and for the near-neutral ones.
    type Sum = ([f64; 3], usize);
    let zero = || (([0.0f64; 3], 0usize), ([0.0f64; 3], 0usize));
    let add = |mut a: (Sum, Sum), b: (Sum, Sum)| {
        for c in 0..3 {
            a.0.0[c] += b.0.0[c];
            a.1.0[c] += b.1.0[c];
        }
        a.0.1 += b.0.1;
        a.1.1 += b.1.1;
        a
    };
    let (all, grey) = buf
        .data
        .par_chunks(16384)
        .fold(zero, |mut acc, chunk| {
            for p in chunk {
                let d = p.map(|v| v as f64);
                let x: [f64; 3] = std::array::from_fn(|c| normalised(l, t, c, d[c]));
                if !x.iter().all(|v| (0.02..0.98).contains(v)) {
                    continue;
                }
                let spread = x.iter().fold(f64::MIN, |a, &b| a.max(b))
                    - x.iter().fold(f64::MAX, |a, &b| a.min(b));
                for c in 0..3 {
                    acc.0.0[c] += d[c];
                }
                acc.0.1 += 1;
                if spread < 0.1 {
                    for c in 0..3 {
                        acc.1.0[c] += d[c];
                    }
                    acc.1.1 += 1;
                }
            }
            acc
        })
        .reduce(zero, add);
    let mean = |(v, n): Sum| (n > 0).then(|| v.map(|x| x / n as f64));
    let mid = [0, 1, 2].map(|c| l[c].mid);
    (mean(all).unwrap_or(mid), mean(grey))
}

/// White balance (temp, tint) that prints density `d` neutral.
fn wb_for_density(l: &Levels, t: ImageType, d: [f64; 3]) -> (f32, f32) {
    curve::balance_wb(std::array::from_fn(|c| normalised(l, t, c, d[c])))
}

/// Auto WB candidates from the grey and mean densities.
pub(crate) fn auto_wb_from(
    l: &Levels,
    t: ImageType,
    grey: [f64; 3],
    mean: [f64; 3],
    confidence: f32,
) -> AutoWb {
    let neutral = wb_for_density(l, t, grey);
    AutoWb {
        neutral,
        warm: (neutral.0 + 6.0, neutral.1 + 1.5),
        cool: (neutral.0 - 6.0, neutral.1),
        avg: wb_for_density(l, t, mean),
        grey,
        mean,
        confidence,
    }
}

/// Auto colour balance. Auto-Neutral prints the image's neutral axis grey
/// at its median tone; without a neutral axis it falls back to the mean of
/// the near-neutral pixels, then to the channel medians, with a confidence
/// that says so. Auto-AVG is the plain gray-world mean of all pixels.
pub fn auto_wb(buf: &Negative, l: &Levels, axis: Option<&NeutralAxis>, t: ImageType) -> AutoWb {
    let (mean, near) = image_means(buf, l, t);
    let (grey, confidence) = match (axis, near) {
        (Some(a), _) => (a.at(l[1].mid), a.steps as f32 / 10.0),
        (None, Some(g)) => (g, 0.2),
        (None, None) => ([0, 1, 2].map(|c| l[c].mid), 0.0),
    };
    auto_wb_from(l, t, grey, mean, confidence)
}

/// Levels that Edit Only frames get instead of an analysis.
pub fn edit_only_levels() -> Levels {
    [ChannelLevels {
        lo: 0.0,
        hi: 1.0,
        mid: 0.5,
        bow: 0.0,
    }; 3]
}

/// (temp, tint) for a WB dropdown choice; `None` keeps the current values.
pub fn wb_for_mode(mode: WbMode, a: &AutoWb) -> Option<(f32, f32)> {
    if let Some((magenta, yellow)) = presets::film_character(mode) {
        return Some((yellow, magenta));
    }
    match mode {
        WbMode::AutoNeutral => Some(a.neutral),
        WbMode::AutoWarm => Some(a.warm),
        WbMode::AutoCool => Some(a.cool),
        WbMode::AutoAvg => Some(a.avg),
        WbMode::AutoMix => Some(((a.neutral.0 + a.warm.0) / 2.0, a.neutral.1)),
        _ => None,
    }
}

use rayon::prelude::*;

use super::{BASE_LEVEL, C41_CROSSTALK, DENSITY_SATURATION, DENSITY_WEIGHTS, Negative};
use crate::engine::color;
use crate::engine::decode::{self, SourceImage};
use crate::engine::presets;
use crate::engine::settings::{FilmBase, ImageType, Settings};

// ---- film base -------------------------------------------------------------------

/// Source values at or above this are clipped: light past the film, or a
/// rebate exposed past the sensor's white. Neither is the base's colour.
const BASE_CLIP: f32 = 0.98;

/// Estimate the film base (brightest, unexposed area) in source space:
/// the average of pixels between the 98.5th and 99.5th brightness percentile,
/// leaving out clipped pixels (unless nearly everything is clipped).
/// Always uses the entire image (uncropped) so that film borders remain
/// available for mask neutralisation even when a crop has been set.
pub fn auto_base(src: &SourceImage, _s: &Settings) -> [f32; 3] {
    let d = &src.data;
    let sums_where = |keep: &(dyn Fn(&[f32; 3]) -> bool + Sync)| -> Vec<(f32, usize)> {
        d.par_iter()
            .enumerate()
            .filter(|(_, p)| keep(p))
            .map(|(i, p)| (p[0] + p[1] + p[2], i))
            .collect()
    };
    let mut sums = sums_where(&|p| p.iter().all(|v| *v < BASE_CLIP));
    if sums.len() < d.len() / 100 {
        sums = sums_where(&|_| true);
    }
    if sums.is_empty() {
        return [1.0; 3];
    }
    // The stable sort this replaces ordered by sum and, on a tie, by original
    // index; NaN sums compared equal. The same key lets us select the
    // percentile band in O(n) and only sort the band itself.
    let key = |a: &(f32, usize), b: &(f32, usize)| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.cmp(&b.1))
    };
    let n = sums.len();
    let lo = ((n as f32 * 0.985) as usize).min(n - 1);
    let hi = ((n as f32 * 0.995) as usize).clamp(lo + 1, n);
    sums.select_nth_unstable_by(lo, key);
    if hi < n {
        sums[lo..].select_nth_unstable_by(hi - lo - 1, key);
    }
    sums[lo..hi].sort_by(key);
    let mut acc = [0.0f64; 3];
    for &(_, i) in &sums[lo..hi] {
        for c in 0..3 {
            acc[c] += d[i][c] as f64;
        }
    }
    let k = (hi - lo) as f64;
    acc.map(|v| ((v / k) as f32).max(1e-4))
}

/// Resolve the base colour for a frame (for Auto, the roll base at the
/// frame's scan exposure takes precedence).
pub fn resolve_base(src: &SourceImage, s: &Settings, roll_base: Option<[f32; 3]>) -> [f32; 3] {
    resolve_base_with(s, roll_base, || auto_base(src, s))
}

/// [`resolve_base`] with the frame's own auto base supplied by `own`, which is
/// called only when that base is actually needed (never for
/// [`FilmBase::Sampled`]). Lets callers cache the expensive
/// [`auto_base`] estimate across preview updates.
pub fn resolve_base_with(
    s: &Settings,
    roll_base: Option<[f32; 3]>,
    own: impl FnOnce() -> [f32; 3],
) -> [f32; 3] {
    match s.film_base {
        FilmBase::Sampled => s.film_base_sample.map(|v| v.max(1e-4)),
        FilmBase::Auto => {
            let own = own();
            roll_base.map_or(own, |r| base_at_exposure(r, own))
        }
        FilmBase::AsShot | FilmBase::Off => own(),
    }
}

/// The roll's film base: the median of its frames' bases.
pub fn roll_base(bases: &[[f32; 3]]) -> [f32; 3] {
    std::array::from_fn(|c| {
        let mut v: Vec<f32> = bases.iter().map(|b| b[c]).collect();
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(1.0)
    })
}

/// The roll's base colour at the scan exposure of a frame whose own base
/// reads `own`. A scanner that exposes every frame for itself (VueScan does)
/// reads the same film base up to 3× brighter on one frame than on the
/// next; against the roll's median base, a thin (night) frame then reads
/// thinner than the base and is taken for flare. Scaled by the channel
/// that brightened most, the base is at least as bright as the frame's own
/// reading in every channel, so no image reads thinner than it.
pub fn base_at_exposure(roll: [f32; 3], own: [f32; 3]) -> [f32; 3] {
    let k = (0..3)
        .map(|c| own[c] / roll[c].max(1e-6))
        .fold(0.0f32, f32::max);
    if k > 0.0 { roll.map(|v| v * k) } else { roll }
}

/// Source-space multipliers from a base colour.
pub fn base_multipliers(src: &SourceImage, s: &Settings, base: [f32; 3]) -> [f32; 3] {
    match s.film_base {
        FilmBase::Auto | FilmBase::Sampled => base.map(|b| BASE_LEVEL / b.max(1e-4)),
        FilmBase::AsShot => {
            let wb = src.as_shot_wb;
            let m = (0..3)
                .map(|c| base[c] * wb[c])
                .fold(0.0f32, f32::max)
                .max(1e-4);
            wb.map(|v| v * BASE_LEVEL / m)
        }
        FilmBase::Off => [1.0; 3],
    }
}

/// Colour model calibration and the base density saturation, applied in density: hue
/// shifts mix each primary towards a neighbour, saturation scales the
/// distance from the neutral axis (channel separation).
fn calibration_matrix(s: &Settings) -> [[f32; 3]; 3] {
    let cal = presets::calibration(s.color_model, s.source);
    let yw = DENSITY_WEIGHTS;
    const K: f32 = 0.25 / 100.0;
    // Primary columns.
    let mut cols = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let hue = [cal.red_hue, cal.green_hue, cal.blue_hue];
    let sat = [cal.red_sat, cal.green_sat, cal.blue_sat];
    // (towards for +hue, towards for −hue)
    let dirs = [(1usize, 2usize), (2, 0), (1, 0)];
    for p in 0..3 {
        let h = hue[p];
        if h > 0.0 {
            cols[p][dirs[p].0] += h * K;
        } else if h < 0.0 {
            cols[p][dirs[p].1] += -h * K;
        }
        let y = cols[p][0] * yw[0] + cols[p][1] * yw[1] + cols[p][2] * yw[2];
        let f = 1.0 + sat[p] / 100.0;
        for c in 0..3 {
            cols[p][c] = y + (cols[p][c] - y) * f;
        }
    }
    let mut m = [[0.0f32; 3]; 3];
    for r in 0..3 {
        for p in 0..3 {
            m[r][p] = cols[p][r];
        }
        let sum: f32 = m[r].iter().sum();
        if sum.abs() > 1e-6 {
            for v in m[r].iter_mut() {
                *v /= sum;
            }
        }
    }
    let f = DENSITY_SATURATION;
    let sat_m: [[f32; 3]; 3] = std::array::from_fn(|r| {
        std::array::from_fn(|c| yw[c] * (1.0 - f) + if r == c { f } else { 0.0 })
    });
    mat_mul_f32(&sat_m, &m)
}

fn mat_mul_f32(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// Dye crosstalk correction: the film's bundled matrix, or the inverse of
/// the generic C-41 mixing, blended with the identity by its strength. Rows
/// are normalised so a neutral density stays neutral.
pub(super) fn crosstalk_correction(s: &Settings) -> [[f32; 3]; 3] {
    let full = match presets::crosstalk_profile(&s.crosstalk) {
        Some(p) => p.matrix,
        None => color::to_f32(&color::mat_inv(&C41_CROSSTALK)),
    };
    let k = (s.crosstalk_strength / 100.0).max(0.0);
    std::array::from_fn(|r| {
        let row: [f32; 3] =
            std::array::from_fn(|c| full[r][c] * k + if r == c { 1.0 - k } else { 0.0 });
        let sum: f32 = row.iter().sum();
        row.map(|v| v / sum)
    })
}

/// Density-space matrix of a frame: crosstalk correction (colour negatives),
/// then the colour model calibration.
fn density_matrix(s: &Settings) -> [[f32; 3]; 3] {
    let cal = calibration_matrix(s);
    if s.image_type == ImageType::Negative && !s.is_monochrome() {
        mat_mul_f32(&cal, &crosstalk_correction(s))
    } else {
        cal
    }
}

/// The scan source implied by a file: demosaiced (LinearRaw) DNGs and
/// files written by scanner software are VueScan / SilverFast DNGs, other
/// raw files digital camera captures, bitmaps TIF scans except the app's own
/// scans (`opticfilm` Software tag), which are linear.
pub fn detect_source(src: &SourceImage) -> crate::engine::settings::Source {
    use crate::engine::settings::Source;
    let sw = src.info.software.to_ascii_lowercase();
    let scanner = ["vuescan", "silverfast"].iter().any(|s| sw.contains(s));
    if src.is_raw && (src.info.linear_raw || scanner) {
        Source::VueScanRaw
    } else if src.is_raw {
        Source::DigitalCamera
    } else if sw.starts_with("opticfilm") {
        Source::LinearScan
    } else {
        Source::TifScan
    }
}

/// Build the negative's density image from linear source pixels: flat
/// field, healed spots, camera matrix, film base neutralisation, `log10`, crosstalk and
/// calibration, then chroma noise reduction.
pub fn prepare_negative(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Negative {
    let mut neg = prepare_density(src, s, base);
    denoise_chroma(&mut neg, src, s);
    attach_local(&mut neg, src, s);
    neg
}

/// Give a negative prepared from `src` with `s`'s geometry its dodge & burn map.
pub fn attach_local(neg: &mut Negative, src: &SourceImage, s: &Settings) {
    let map = decode::GeometryMap::new(
        src.width,
        src.height,
        s.rotation,
        s.flip_h,
        s.straighten,
        s.crop,
    );
    neg.local = crate::engine::burn::exposure_map(&s.burn, &map, src.width, src.height)
        .filter(|m| m.len() == neg.data.len());
}

/// The chroma noise reduction `prepare_negative` applies, for a negative
/// prepared from `src` by [`prepare_density`].
pub fn denoise_chroma(neg: &mut Negative, src: &SourceImage, s: &Settings) {
    if s.is_monochrome() {
        return;
    }
    let full = src.info.full_width.max(src.info.full_height);
    let scale = if full == 0 {
        1.0
    } else {
        (src.long_edge() as f32 / full as f32).min(1.0)
    };
    crate::engine::denoise::chroma(neg, s.chroma_denoise, scale);
}

/// [`prepare_negative`] without the chroma noise reduction.
pub fn prepare_density(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Negative {
    let flat = s
        .flat_field
        .as_deref()
        .and_then(crate::engine::flat::get)
        .map(|f| f.apply(&src.data, src.width, src.height));
    let flat = flat.as_deref().unwrap_or(&src.data);
    let healed = (!s.heal.is_empty())
        .then(|| crate::engine::heal::apply(flat, src.width, src.height, &s.heal));
    let (d, w, h) = decode::geometry(
        healed.as_deref().unwrap_or(flat),
        src.width,
        src.height,
        s.rotation,
        s.flip_h,
        s.straighten,
        s.crop,
    );
    let edit_only = s.image_type == ImageType::EditOnly;
    // Already positive scans keep their own levels: density is −log10 of
    // the linear value.
    // Bitmaps are decoded as sRGB-encoded unless their profile says
    // otherwise; linear (gamma 1.0) scans hold linear values, so undo that
    // decode.
    let linear_scan =
        !src.is_raw && !src.info.icc_trc && s.source == crate::engine::settings::Source::LinearScan;
    let base = if linear_scan {
        base.map(color::srgb_encode)
    } else {
        base
    };
    let (mul, level) = if edit_only {
        ([1.0; 3], 1.0)
    } else {
        (base_multipliers(src, s, base), BASE_LEVEL)
    };
    let to_lin = src.to_melissa;
    let m = density_matrix(s);
    let mono = s.is_monochrome();
    let yw = DENSITY_WEIGHTS;
    let data = d
        .par_iter()
        .map(|p| {
            let p = if linear_scan {
                p.map(color::srgb_encode)
            } else {
                *p
            };
            let t = color::mul3(&to_lin, [p[0] * mul[0], p[1] * mul[1], p[2] * mul[2]]);
            let dens = t.map(|v| (level / v.max(1e-5)).log10());
            if edit_only {
                return dens;
            }
            let dens = color::mul3(&m, dens);
            if mono {
                let y = dens[0] * yw[0] + dens[1] * yw[1] + dens[2] * yw[2];
                [y, y, y]
            } else {
                dens
            }
        })
        .collect();
    Negative::new(w, h, data)
}

#[cfg(test)]
mod tests {
    use super::{BASE_CLIP, auto_base};
    use crate::engine::decode::SourceImage;
    use crate::engine::settings::Settings;

    /// The sort-based implementation `auto_base` used before selection; the
    /// select version must reproduce it bit for bit.
    fn auto_base_reference(src: &SourceImage) -> [f32; 3] {
        let d = &src.data;
        let sums_where = |keep: &dyn Fn(&[f32; 3]) -> bool| -> Vec<(f32, usize)> {
            d.iter()
                .enumerate()
                .filter(|(_, p)| keep(p))
                .map(|(i, p)| (p[0] + p[1] + p[2], i))
                .collect()
        };
        let mut sums = sums_where(&|p| p.iter().all(|v| *v < BASE_CLIP));
        if sums.len() < d.len() / 100 {
            sums = sums_where(&|_| true);
        }
        if sums.is_empty() {
            return [1.0; 3];
        }
        sums.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let n = sums.len();
        let lo = ((n as f32 * 0.985) as usize).min(n - 1);
        let hi = ((n as f32 * 0.995) as usize).clamp(lo + 1, n);
        let mut acc = [0.0f64; 3];
        for &(_, i) in &sums[lo..hi] {
            for c in 0..3 {
                acc[c] += d[i][c] as f64;
            }
        }
        let k = (hi - lo) as f64;
        acc.map(|v| ((v / k) as f32).max(1e-4))
    }

    fn image(data: Vec<[f32; 3]>, width: usize) -> SourceImage {
        let height = data.len() / width;
        SourceImage {
            width,
            height,
            data,
            to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            as_shot_wb: [1.0; 3],
            is_raw: false,
            info: Default::default(),
        }
    }

    fn assert_same_as_reference(src: &SourceImage, what: &str) {
        let new = auto_base(src, &Settings::default());
        let old = auto_base_reference(src);
        assert_eq!(
            new.map(f32::to_bits),
            old.map(f32::to_bits),
            "{what}: {new:?} != {old:?}"
        );
    }

    #[test]
    fn auto_base_matches_reference_on_random_images() {
        // Small deterministic LCG, so the test needs no dependency and is
        // reproducible.
        let mut state = 0x1234_5678u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        for seed in 0..4 {
            let data: Vec<[f32; 3]> = (0..120 * 80)
                .map(|_| [next() * 0.97, next() * 0.97, next() * 0.97])
                .collect();
            assert_same_as_reference(&image(data, 120), &format!("random {seed}"));
        }
    }

    #[test]
    fn auto_base_matches_reference_with_tied_sums() {
        // Every pattern sums to exactly 1.0 in f32, so all indices tie and the
        // index tiebreak has to reproduce the stable sort's order.
        let patterns = [
            [0.25f32, 0.25, 0.5],
            [0.5, 0.25, 0.25],
            [0.25, 0.5, 0.25],
            [0.125, 0.375, 0.5],
        ];
        let data: Vec<[f32; 3]> = (0..90 * 70).map(|i| patterns[i % patterns.len()]).collect();
        assert_same_as_reference(&image(data, 90), "tied sums");
    }

    #[test]
    fn auto_base_matches_reference_when_clipped() {
        // Everything clipped: the clip filter empties the list, the fallback
        // takes every pixel, and the band is the whole image.
        let src = image(vec![[1.0; 3]; 64 * 64], 64);
        assert_same_as_reference(&src, "fully clipped");
        // Mostly clipped, so the fallback path runs but pixels still vary.
        let data: Vec<[f32; 3]> = (0..64 * 64)
            .map(|i| {
                if i % 200 == 0 {
                    [0.9, 0.8, 0.7]
                } else {
                    [1.0, 1.0, 1.0]
                }
            })
            .collect();
        assert_same_as_reference(&image(data, 64), "mostly clipped");
    }
}

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::float32x4_t;
use std::borrow::Cow;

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

/// Brightness bins the film-base histogram counts pixel sums into: 4096 steps
/// over `[0.0, 3.0)`, the range three channels just under [`BASE_CLIP`] span.
const BINS: usize = 4096;
/// Bin of a sum below 0.0.
const BIN_NEG: usize = 0;
/// Bin of a sum at or above 3.0 (a pixel only the unfiltered fallback sees).
const BIN_HIGH: usize = BINS + 1;
/// Bin of a NaN sum: only the unfiltered fallback can reach it, and it sends
/// the estimate down the exact route.
const BIN_NAN: usize = BINS + 2;
/// Every bin, the negative end included.
const HIST_BINS: usize = BIN_NAN + 1;
/// Pixels per task in the histogram passes.
const SCAN_CHUNK: usize = 16_384;

/// The bin a summed pixel falls in. Monotone in the sum, so a run of bins is a
/// contiguous run of the sums in sorted order; sums that compare equal
/// (`-0.0` and `0.0`) share a bin.
#[inline]
fn sum_bin(s: f32) -> usize {
    // Bins per unit of sum.
    const SCALE: f32 = BINS as f32 / 3.0;
    if s.is_nan() {
        BIN_NAN
    } else if s < 0.0 {
        BIN_NEG
    } else if s < 3.0 {
        1 + ((s * SCALE) as usize).min(BINS - 1)
    } else {
        BIN_HIGH
    }
}

/// A pixel's sum and index packed into one `u64` whose plain integer order is
/// exactly the order the estimate sorts by: the sum's bits mapped to preserve
/// their order (so the band is selected and sorted with integer compares), and
/// the index in the low half for the tie-break. `-0.0` is folded onto `0.0`,
/// which the comparison treats as equal and orders by index.
///
/// The index has to fit in 32 bits, which a frame of 12 bytes per pixel cannot
/// exceed.
#[inline]
fn sum_key(s: f32, i: usize) -> u64 {
    let bits = (s + 0.0).to_bits();
    // Negative values keep their order by their inverted bits, which puts them
    // below every positive one.
    let ordered = if (bits as i32) < 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    };
    ((ordered as u64) << 32) | i as u64
}

/// The index [`sum_key`] packed.
#[inline]
fn key_index(key: u64) -> usize {
    (key & 0xffff_ffff) as usize
}

/// One chunk's worth of the first pass: how many pixel sums fell in each bin.
///
/// The bins live on the heap because the accumulator is moved through rayon's
/// work splitting, and a 32 KB value copied at every split overflows a worker
/// thread's stack.
struct Hist {
    bins: Box<[u32; HIST_BINS]>,
    /// Whether a counted sum was NaN, which breaks the bins' order.
    nan: bool,
}

impl Hist {
    fn new() -> Self {
        Self {
            bins: Box::new([0; HIST_BINS]),
            nan: false,
        }
    }

    /// Count one pixel; `FILTERED` leaves the clipped ones out.
    #[inline]
    fn add<const FILTERED: bool>(&mut self, p: &[f32; 3]) {
        if FILTERED && !(p[0] < BASE_CLIP && p[1] < BASE_CLIP && p[2] < BASE_CLIP) {
            return;
        }
        let s = p[0] + p[1] + p[2];
        self.bins[sum_bin(s)] += 1;
        // The clip filter cannot pass a NaN sum (a NaN channel always fails
        // it), so only the unfiltered pass has to look for one.
        if !FILTERED {
            self.nan |= s.is_nan();
        }
    }

    /// Pixels counted: the bins hold small integers, so their sum is the count.
    fn count(&self) -> usize {
        self.bins.iter().map(|&c| c as usize).sum()
    }

    /// Counts are integers, so the order the chunks merge in never matters.
    fn merge(mut self, other: Self) -> Self {
        for (a, b) in self.bins.iter_mut().zip(other.bins.iter()) {
            *a += b;
        }
        self.nan |= other.nan;
        self
    }
}

/// `d`'s pixel sums, binned; `FILTERED` leaves the clipped ones out.
fn histogram<const FILTERED: bool>(d: &[[f32; 3]]) -> Hist {
    d.par_chunks(SCAN_CHUNK)
        .fold(Hist::new, |mut hist, chunk| {
            for p in chunk {
                hist.add::<FILTERED>(p);
            }
            hist
        })
        .reduce(Hist::new, Hist::merge)
}

/// The first and last bin the ranks `lo..hi` of the sorted sums span, and how
/// many sums are ordered before the first of them.
fn band_bins(hist: &Hist, lo: usize, hi: usize) -> (usize, usize, usize) {
    let (mut before, mut first) = (0, None);
    let mut last = HIST_BINS - 1;
    for (b, &count) in hist.bins.iter().enumerate() {
        let count = count as usize;
        if count == 0 {
            continue;
        }
        if first.is_none() && before + count > lo {
            first = Some((b, before));
        }
        if before + count >= hi {
            last = b;
            break;
        }
        before += count;
    }
    let (b_lo, before) = first.expect("ranks lie inside the counted pixels");
    (b_lo, last, before)
}

/// Average the source pixels of a run of packed keys, in sorted order.
fn average_band(d: &[[f32; 3]], band: &[u64]) -> [f32; 3] {
    let mut acc = [0.0f64; 3];
    for &key in band {
        let i = key_index(key);
        for c in 0..3 {
            acc[c] += d[i][c] as f64;
        }
    }
    let k = band.len() as f64;
    acc.map(|v| ((v / k) as f32).max(1e-4))
}

/// Estimate the film base (brightest, unexposed area) in source space:
/// the average of pixels between the 98.5th and 99.5th brightness percentile,
/// leaving out clipped pixels (unless nearly everything is clipped).
/// Always uses the entire image (uncropped) so that film borders remain
/// available for mask neutralisation even when a crop has been set.
pub fn auto_base(src: &SourceImage, _s: &Settings) -> [f32; 3] {
    let d = &src.data;
    debug_assert!(d.len() < u32::MAX as usize);
    // First pass: count the unclipped pixels per brightness bin. The clipped
    // set is the one that almost always wins; when nearly everything is
    // clipped, it is dropped and the pass repeated over every pixel.
    let mut keep_all = false;
    let mut hist = histogram::<true>(d);
    let mut n = hist.count();
    if n < d.len() / 100 {
        keep_all = true;
        hist = histogram::<false>(d);
        n = hist.count();
    }
    if n == 0 {
        return [1.0; 3];
    }
    if hist.nan {
        // A NaN sum compares equal to everything, so bins no longer follow the
        // sort's order (and the frame is beyond what a scan can produce).
        return auto_base_exact(d);
    }
    // The stable sort this replaces ordered by sum and, on a tie, by original
    // index. Within the band the two orders agree and no ties are left, so
    // only the band's own members have to be compared.
    let lo = ((n as f32 * 0.985) as usize).min(n - 1);
    let hi = ((n as f32 * 0.995) as usize).clamp(lo + 1, n);
    let (b_lo, b_hi, before) = band_bins(&hist, lo, hi);
    // Second pass: keep only the keys in those bins, a percent or two of the
    // frame instead of every pixel, then select the band inside them.
    let parts: Vec<Vec<u64>> = d
        .par_chunks(SCAN_CHUNK)
        .enumerate()
        .map(|(chunk, pixels)| {
            let base = chunk * SCAN_CHUNK;
            let mut keys = Vec::with_capacity(pixels.len() / 8);
            for (k, p) in pixels.iter().enumerate() {
                if !keep_all && (p[0] >= BASE_CLIP || p[1] >= BASE_CLIP || p[2] >= BASE_CLIP) {
                    continue;
                }
                let s = p[0] + p[1] + p[2];
                if (b_lo..=b_hi).contains(&sum_bin(s)) {
                    keys.push(sum_key(s, base + k));
                }
            }
            keys
        })
        .collect();
    let mut band: Vec<u64> = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for mut part in parts {
        band.append(&mut part);
    }
    let (off, end) = (lo - before, hi - before);
    band.select_nth_unstable(off);
    if end < band.len() {
        band[off..].select_nth_unstable(end - off - 1);
    }
    band[off..end].sort_unstable();
    average_band(d, &band[off..end])
}

/// [`auto_base`] the slow way, over every pixel: the selection the histogram
/// route reproduces, kept for frames whose sums include a NaN.
fn auto_base_exact(d: &[[f32; 3]]) -> [f32; 3] {
    let keys_where = |keep: &(dyn Fn(&[f32; 3]) -> bool + Sync)| -> Vec<u64> {
        d.par_iter()
            .enumerate()
            .filter(|(_, p)| keep(p))
            .map(|(i, p)| sum_key(p[0] + p[1] + p[2], i))
            .collect()
    };
    let mut keys = keys_where(&|p| p.iter().all(|v| *v < BASE_CLIP));
    if keys.len() < d.len() / 100 {
        keys = keys_where(&|_| true);
    }
    if keys.is_empty() {
        return [1.0; 3];
    }
    let n = keys.len();
    let lo = ((n as f32 * 0.985) as usize).min(n - 1);
    let hi = ((n as f32 * 0.995) as usize).clamp(lo + 1, n);
    keys.select_nth_unstable(lo);
    if hi < n {
        keys[lo..].select_nth_unstable(hi - lo - 1);
    }
    keys[lo..hi].sort_unstable();
    average_band(d, &keys[lo..hi])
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

// ---- density ---------------------------------------------------------------------

/// Pixels per task in the density passes: a chunk of a few hundred KB stays in
/// cache while it is transformed.
const DENSITY_CHUNK: usize = 4096;

/// [`prepare_density`]'s per-pixel constants, combined once so a pixel needs no
/// matrix lookups and only `log10`s.
struct Density {
    /// Camera matrix with the base multipliers folded into its columns.
    to_lin: [[f32; 3]; 3],
    /// `log10` of the level the film base is mapped to.
    log_level: f32,
    /// Crosstalk correction and calibration, in density.
    m: [[f32; 3]; 3],
    /// [`DENSITY_WEIGHTS`] folded through `m`: the monochrome luma row.
    mono: [f32; 3],
}

/// One pixel of the density transform. `EDIT` stops at the `log10` (already
/// positive scans keep their own levels) and `MONO` prints it as the weighted
/// luma; both are compile-time, so the common path has no per-pixel branches.
///
/// `log10(level / v)` is `log10(level) - log10(v)`, which trades a division and
/// a `log10` for a subtraction.
#[inline(always)]
fn density1<const EDIT: bool, const MONO: bool>(k: &Density, p: [f32; 3]) -> [f32; 3] {
    let t = color::mul3(&k.to_lin, p);
    let d = [
        k.log_level - t[0].max(1e-5).log10(),
        k.log_level - t[1].max(1e-5).log10(),
        k.log_level - t[2].max(1e-5).log10(),
    ];
    if EDIT {
        d
    } else if MONO {
        let y = k.mono[0] * d[0] + k.mono[1] * d[1] + k.mono[2] * d[2];
        [y, y, y]
    } else {
        color::mul3(&k.m, d)
    }
}

/// The four-wide `log10` the density transform uses: the exponent is split off
/// and `ln(m)` comes from the odd series `2s(1 + s²/3 + s⁴/5 + s⁶/7 + s⁸/9)`
/// with `s = (m − 1)/(m + 1)` over `m ∈ [1/√2, √2)` (where `|s| ≤ 0.172`), so
/// it is accurate to about an ULP over the whole range the transform feeds it
/// and stays strictly monotone.
///
/// `x` must be positive and finite: the transform clamps it to at least `1e-5`.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn log10_f32x4(x: float32x4_t) -> float32x4_t {
    use std::arch::aarch64::*;
    use std::f32::consts::{LOG10_2, LOG10_E};

    // The sum is `e * LOG10_2 + ln(m) * LOG10_E`.
    // `0x3f80_0000 - bits(1/√2)`: adding it splits the bits into the exponent
    // and a mantissa folded into `[1/√2, √2)`.
    const SPLIT: u32 = 0x3f80_0000 - 0x3f35_04f3;
    // SAFETY: register arithmetic only; no memory is touched.
    unsafe {
        let u = vaddq_u32(vreinterpretq_u32_f32(x), vdupq_n_u32(SPLIT));
        let e = vcvtq_f32_s32(vsubq_s32(
            vreinterpretq_s32_u32(vshrq_n_u32::<23>(u)),
            vdupq_n_s32(127),
        ));
        let m = vreinterpretq_f32_u32(vaddq_u32(
            vandq_u32(u, vdupq_n_u32(0x007f_ffff)),
            vdupq_n_u32(0x3f35_04f3),
        ));
        let one = vdupq_n_f32(1.0);
        let s = vdivq_f32(vsubq_f32(m, one), vaddq_f32(m, one));
        let s2 = vmulq_f32(s, s);
        let mut p = vmulq_n_f32(s2, 1.0 / 9.0);
        p = vfmaq_f32(vdupq_n_f32(1.0 / 7.0), s2, p);
        p = vfmaq_f32(vdupq_n_f32(1.0 / 5.0), s2, p);
        p = vfmaq_f32(vdupq_n_f32(1.0 / 3.0), s2, p);
        p = vfmaq_f32(one, s2, p);
        let ln_m = vmulq_n_f32(vmulq_f32(s, p), 2.0);
        vfmaq_n_f32(vmulq_n_f32(e, LOG10_2), ln_m, LOG10_E)
    }
}

/// `w · v` as one four-wide value, for a row of [`Density::m`] or the
/// monochrome luma.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn dot3(w: [f32; 3], r: float32x4_t, g: float32x4_t, b: float32x4_t) -> float32x4_t {
    use std::arch::aarch64::*;
    // SAFETY: register arithmetic only; no memory is touched.
    unsafe { vfmaq_n_f32(vfmaq_n_f32(vmulq_n_f32(r, w[0]), g, w[1]), b, w[2]) }
}

/// `m · v`, four-wide.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn mat3(
    m: [[f32; 3]; 3],
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    (
        dot3(m[0], r, g, b),
        dot3(m[1], r, g, b),
        dot3(m[2], r, g, b),
    )
}

/// Four pixels of the density transform at once: one deinterleaving load and
/// store, three four-wide `log10`s and matrix rows broadcast to coefficients.
/// `EDIT` and `MONO` are the compile-time modes of [`density1`].
///
/// # Safety
///
/// `src` must be readable and `dst` writable for twelve `f32`s. They may be the
/// same twelve floats (the in-place case), as each pixel is loaded before it is
/// stored.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn density4<const EDIT: bool, const MONO: bool>(
    k: &Density,
    src: *const f32,
    dst: *mut f32,
) {
    use std::arch::aarch64::*;
    // SAFETY: the caller promises the twelve floats; the logarithms' inputs are
    // clamped to at least 1e-5, so they are positive and finite.
    unsafe {
        let rgb = vld3q_f32(src);
        let (r, g, b) = (rgb.0, rgb.1, rgb.2);
        let (t0, t1, t2) = mat3(k.to_lin, r, g, b);
        let min = vdupq_n_f32(1e-5);
        let lvl = vdupq_n_f32(k.log_level);
        let d0 = vsubq_f32(lvl, log10_f32x4(vmaxq_f32(t0, min)));
        let d1 = vsubq_f32(lvl, log10_f32x4(vmaxq_f32(t1, min)));
        let d2 = vsubq_f32(lvl, log10_f32x4(vmaxq_f32(t2, min)));
        let (o0, o1, o2) = if EDIT {
            (d0, d1, d2)
        } else if MONO {
            let y = dot3(k.mono, d0, d1, d2);
            (y, y, y)
        } else {
            mat3(k.m, d0, d1, d2)
        };
        vst3q_f32(dst, float32x4x3_t(o0, o1, o2));
    }
}

/// [`density1`] over `src` into `dst`, four pixels at a time where NEON is
/// available.
#[inline]
fn density_chunk<const EDIT: bool, const MONO: bool>(
    k: &Density,
    src: &[[f32; 3]],
    dst: &mut [[f32; 3]],
) {
    #[cfg(target_arch = "aarch64")]
    {
        let n = dst.len();
        let (sp, dp) = (src.as_ptr().cast::<f32>(), dst.as_mut_ptr().cast::<f32>());
        let mut i = 0;
        while i + 4 <= n {
            // SAFETY: `i + 4 <= n` pixels are in both slices, so each pointer
            // addresses twelve floats inside its own buffer.
            unsafe { density4::<EDIT, MONO>(k, sp.add(i * 3), dp.add(i * 3)) };
            i += 4;
        }
        for (d, s) in dst[i..].iter_mut().zip(&src[i..]) {
            *d = density1::<EDIT, MONO>(k, *s);
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for (d, s) in dst.iter_mut().zip(src) {
        *d = density1::<EDIT, MONO>(k, *s);
    }
}

/// [`density_chunk`] over a buffer that is transformed in place.
#[inline]
fn density_chunk_in_place<const EDIT: bool, const MONO: bool>(k: &Density, data: &mut [[f32; 3]]) {
    #[cfg(target_arch = "aarch64")]
    {
        let n = data.len();
        let p = data.as_mut_ptr().cast::<f32>();
        let mut i = 0;
        while i + 4 <= n {
            // SAFETY: `i + 4 <= n` pixels, so twelve floats are readable and
            // writable; source and destination are the same twelve, and each
            // pixel is loaded before it is stored.
            unsafe { density4::<EDIT, MONO>(k, p.add(i * 3), p.add(i * 3)) };
            i += 4;
        }
        for p in &mut data[i..] {
            *p = density1::<EDIT, MONO>(k, *p);
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for p in data {
        *p = density1::<EDIT, MONO>(k, *p);
    }
}

/// The transformed frame: in place when geometry already owns the buffer, and
/// straight out of the borrowed source when it does not.
fn density_transform<const EDIT: bool, const MONO: bool>(
    k: &Density,
    d: Cow<'_, [[f32; 3]]>,
) -> Vec<[f32; 3]> {
    match d {
        Cow::Owned(mut data) => {
            data.par_chunks_mut(DENSITY_CHUNK)
                .for_each(|chunk| density_chunk_in_place::<EDIT, MONO>(k, chunk));
            data
        }
        Cow::Borrowed(src) => {
            let mut data = vec![[0.0f32; 3]; src.len()];
            data.par_chunks_mut(DENSITY_CHUNK)
                .zip(src.par_chunks(DENSITY_CHUNK))
                .for_each(|(dst, src)| density_chunk::<EDIT, MONO>(k, src, dst));
            data
        }
    }
}

/// [`prepare_negative`] without the chroma noise reduction.
///
/// The frame is borrowed until something has to write, transformed in place
/// when geometry already copied it, and four pixels are `log10`ed at a time on
/// NEON; the arithmetic matches the scalar form up to float rounding.
pub fn prepare_density(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Negative {
    let mut buf: Cow<'_, [[f32; 3]]> = Cow::Borrowed(&src.data[..]);
    if let Some(f) = s.flat_field.as_deref().and_then(crate::engine::flat::get) {
        buf = Cow::Owned(f.apply(&buf, src.width, src.height));
    }
    if !s.heal.is_empty() {
        buf = Cow::Owned(crate::engine::heal::apply(
            &buf, src.width, src.height, &s.heal,
        ));
    }
    let (d, w, h) = decode::geometry_cow(
        buf,
        src.width,
        src.height,
        s.rotation,
        s.flip_h,
        s.straighten,
        s.crop,
    );
    // Bitmaps are decoded as sRGB-encoded unless their profile says
    // otherwise; linear (gamma 1.0) scans hold linear values, so undo that
    // decode. Done once, over the frame, so no pixel loop branches on it.
    let linear_scan =
        !src.is_raw && !src.info.icc_trc && s.source == crate::engine::settings::Source::LinearScan;
    let d = if linear_scan {
        let mut v = d.into_owned();
        v.par_chunks_mut(DENSITY_CHUNK).for_each(|chunk| {
            for p in chunk {
                *p = p.map(color::srgb_encode);
            }
        });
        Cow::Owned(v)
    } else {
        d
    };
    let base = if linear_scan {
        base.map(color::srgb_encode)
    } else {
        base
    };
    let edit_only = s.image_type == ImageType::EditOnly;
    // Already positive scans keep their own levels: density is −log10 of
    // the linear value.
    let (mul, level) = if edit_only {
        ([1.0; 3], 1.0)
    } else {
        (base_multipliers(src, s, base), BASE_LEVEL)
    };
    let to_lin = src.to_melissa;
    let to_lin: [[f32; 3]; 3] = std::array::from_fn(|r| {
        [
            to_lin[r][0] * mul[0],
            to_lin[r][1] * mul[1],
            to_lin[r][2] * mul[2],
        ]
    });
    let m = density_matrix(s);
    let yw = DENSITY_WEIGHTS;
    let k = Density {
        to_lin,
        log_level: level.log10(),
        m,
        mono: std::array::from_fn(|c| yw[0] * m[0][c] + yw[1] * m[1][c] + yw[2] * m[2][c]),
    };
    let data = match (edit_only, s.is_monochrome()) {
        (true, _) => density_transform::<true, false>(&k, d),
        (false, true) => density_transform::<false, true>(&k, d),
        (false, false) => density_transform::<false, false>(&k, d),
    };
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

/// The four-wide `log10` has to be as accurate as the scalar one and monotone,
/// or a density ramp would print with banding or reversed steps.
#[cfg(all(test, target_arch = "aarch64"))]
mod neon {
    use super::log10_f32x4;
    use std::arch::aarch64::{vdupq_n_f32, vst1q_f32};

    /// [`log10_f32x4`] of one value.
    fn log10(x: f32) -> f32 {
        let mut out = [0.0f32; 4];
        // SAFETY: one value register in, four lanes written into a local array.
        unsafe {
            vst1q_f32(out.as_mut_ptr(), log10_f32x4(vdupq_n_f32(x)));
        }
        out[0]
    }

    #[test]
    fn neon_log10_is_accurate_and_monotone() {
        // Spaced logarithmically, so the tiny values the density clamp allows
        // are covered as densely as the bright ones.
        const N: usize = 100_000;
        let (lo, hi) = (1e-5f64, 10.0f64);
        let (mut worst, mut at, mut prev) = (0.0f64, 0.0f32, f32::NEG_INFINITY);
        for i in 0..N {
            let x = (lo * (hi / lo).powf(i as f64 / (N - 1) as f64)) as f32;
            let got = log10(x);
            let err = (got as f64 - x.log10() as f64).abs();
            if err > worst {
                worst = err;
                at = x;
            }
            assert!(got >= prev, "not monotone at {x:e}: {got} < {prev}");
            prev = got;
        }
        eprintln!("neon log10: max error {worst:e} at {at:e}");
        assert!(worst < 1e-6, "max error {worst:e} at {at:e}");
    }
}

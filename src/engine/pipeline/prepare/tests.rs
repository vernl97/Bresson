#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::{vdupq_n_f32, vst1q_f32};

use super::base::{BASE_CLIP, auto_base};
#[cfg(target_arch = "aarch64")]
use super::neon::log10_f32x4;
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

// The four-wide `log10` has to be as accurate as the scalar one and monotone,
// or a density ramp would print with banding or reversed steps.
/// [`log10_f32x4`] of one value.
#[cfg(target_arch = "aarch64")]
fn log10(x: f32) -> f32 {
    let mut out = [0.0f32; 4];
    // SAFETY: one value register in, four lanes written into a local array.
    unsafe {
        vst1q_f32(out.as_mut_ptr(), log10_f32x4(vdupq_n_f32(x)));
    }
    out[0]
}

#[cfg(target_arch = "aarch64")]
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

// ---- module-boundary contract tests -----------------------------------

fn density_with_base(base: [f32; 3]) -> crate::engine::pipeline::Negative {
    let src = image(vec![[0.5, 0.4, 0.3]], 1);
    super::prepare_density(&src, &Settings::default(), base)
}

#[test]
#[should_panic(expected = "film base")]
fn density_rejects_nan_base() {
    let _ = density_with_base([f32::NAN, 0.7, 0.5]);
}

#[test]
#[should_panic(expected = "film base")]
fn density_rejects_zero_base() {
    let _ = density_with_base([0.9, 0.0, 0.5]);
}

#[test]
#[should_panic(expected = "film base")]
fn density_rejects_negative_base() {
    let _ = density_with_base([0.9, 0.7, -0.5]);
}

#[test]
#[should_panic(expected = "film base")]
fn density_rejects_infinite_base() {
    let _ = density_with_base([0.9, 0.7, f32::INFINITY]);
}

#[test]
fn zero_size_source_prepares_to_empty_negative() {
    let src = SourceImage {
        width: 0,
        height: 0,
        data: Vec::new(),
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    };
    let neg = super::prepare_density(&src, &Settings::default(), [0.9, 0.7, 0.5]);
    assert_eq!((neg.width, neg.height), (0, 0));
    assert!(neg.data.is_empty());
}

#[test]
fn nan_pixel_produces_finite_density() {
    let src = image(vec![[f32::NAN, 0.5, 0.5], [0.1, 0.5, 0.9]], 2);
    let neg = super::prepare_density(&src, &Settings::default(), [0.9, 0.7, 0.5]);
    assert_eq!(neg.data.len(), 2);
    assert!(
        neg.data.iter().flatten().all(|v| v.is_finite()),
        "{:?}",
        neg.data
    );
}

#[test]
fn roll_base_of_no_frames_is_white() {
    assert_eq!(super::roll_base(&[]), [1.0; 3]);
}

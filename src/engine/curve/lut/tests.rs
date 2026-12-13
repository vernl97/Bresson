//! Slice X4: reference copies of the print lookups, bit-identity against
//! them, and an ignored micro-benchmark of old against new.

use super::super::levels::ChannelLevels;
use super::*;
use crate::engine::settings::ToneProfile;

fn levels() -> Levels {
    [
        ChannelLevels {
            lo: 0.10,
            hi: 1.00,
            mid: 0.50,
            bow: 0.15,
        },
        ChannelLevels {
            lo: 0.12,
            hi: 1.10,
            mid: 0.58,
            bow: 0.0,
        },
        ChannelLevels {
            lo: 0.15,
            hi: 1.25,
            mid: 0.66,
            bow: -0.2,
        },
    ]
}

/// [`lerp_lut`] as the general [`lerp_table`] computes it: same clamp,
/// same index, same interpolation.
fn lerp_lut_reference(v: &[f32], x: f32) -> f32 {
    lerp_table(v, x)
}

/// `apply_rgb` before the specialised table lookup.
fn apply_rgb_reference(lut: &CurveLut, d: [f32; 3]) -> [f32; 3] {
    let x: [f32; 3] = std::array::from_fn(|c| lerp_table(&lut.tone[c], CurveLut::index(d[c])));
    rgb_tone(x, |v| lerp_table(&lut.profile, profile_index(v))).map(|v| v.clamp(0.0, 1.0))
}

/// `apply_rgb_shifted` before the specialised table lookup.
fn apply_rgb_shifted_reference(lut: &CurveLut, d: [f32; 3], shift: f32) -> [f32; 3] {
    let x: [f32; 3] =
        std::array::from_fn(|c| lerp_table(&lut.tone[c], CurveLut::index(d[c])) + shift);
    rgb_tone(x, |v| lerp_table(&lut.profile, profile_index(v))).map(|v| v.clamp(0.0, 1.0))
}

fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|c| a[c].to_bits() == b[c].to_bits() || (a[c].is_nan() && b[c].is_nan()))
}

fn densities() -> Vec<[f32; 3]> {
    let mut v = Vec::new();
    // Dense grid across and beyond the table's span, including the
    // endpoints where the clamp and the last interval meet.
    for i in 0..=60 {
        for j in 0..=6 {
            let d = -0.6 + i as f32 * 5.2 / 60.0;
            let e = -0.5 + j as f32 * 0.2;
            v.push([d, e, 2.0]);
        }
    }
    for c in [
        [-0.5, -0.5, -0.5],
        [4.5, 4.5, 4.5],
        [-1e9, 1e9, 0.0],
        [f32::NAN, 0.5, 0.5],
        [0.5, f32::INFINITY, 0.5],
        [0.5, 0.5, f32::NEG_INFINITY],
        [-0.0, 0.0, 1e-45],
    ] {
        v.push(c);
    }
    let mut state = 0x2545_f491u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    for _ in 0..4000 {
        v.push([
            next() * 6.0 - 0.75,
            next() * 6.0 - 0.75,
            next() * 6.0 - 0.75,
        ]);
    }
    v
}

/// The constant-length lookup and the hoisted locals in `rgb_tone`
/// leave every print bit-identical, for every tone profile and for the
/// unconverted view.
#[test]
fn print_matches_reference() {
    let d = densities();
    for &p in ToneProfile::ALL {
        for s in [
            Settings {
                tone_profile: p,
                ..Settings::default()
            },
            Settings {
                tone_profile: p,
                contrast: 50.0,
                whites: 100.0,
                blacks: -100.0,
                highlights: 50.0,
                shadows: -50.0,
                glow: 20.0,
                fade: -20.0,
                ..Settings::default()
            },
        ] {
            let lut = CurveLut::new(&levels(), &s);
            check_lut(&lut, &d);
        }
    }
    let neg = CurveLut::negative_view();
    check_lut(&neg, &d);
}

fn check_lut(lut: &CurveLut, d: &[[f32; 3]]) {
    for p in d {
        assert!(
            same(lut.apply_rgb(*p), apply_rgb_reference(lut, *p)),
            "{p:?}"
        );
        for shift in [0.0f32, 0.0323, -0.5, 2.0] {
            assert!(
                same(
                    lut.apply_rgb_shifted(*p, shift),
                    apply_rgb_shifted_reference(lut, *p, shift)
                ),
                "{p:?} shift {shift}"
            );
            assert_eq!(
                lut.max_print_tone(*p, shift).to_bits(),
                max_print_tone_reference(lut, *p, shift).to_bits(),
                "{p:?} shift {shift}"
            );
        }
        for c in 0..3 {
            assert!(same(
                [lut.apply(c, p[c]), 0.0, 0.0],
                [
                    lerp_lut_reference(&lut.lut[c], CurveLut::index(p[c])),
                    0.0,
                    0.0
                ]
            ));
        }
    }
    for i in [0usize, 1, LUT_SIZE - 2, LUT_SIZE - 1] {
        let x = i as f32;
        assert_eq!(
            lerp_lut(&lut.profile, x).to_bits(),
            lerp_table(&lut.profile, x).to_bits()
        );
    }
    for x in [-1.0f32, -0.5, 0.0, 0.25, 1.0, 1.5, 2.0, 8191.0, 8192.0, 1e9] {
        assert_eq!(
            lerp_lut(&lut.profile, x).to_bits(),
            lerp_table(&lut.profile, x).to_bits(),
            "lerp at {x}"
        );
    }
}

fn max_print_tone_reference(lut: &CurveLut, d: [f32; 3], shift: f32) -> f32 {
    (0..3)
        .map(|c| lerp_table(&lut.tone[c], CurveLut::index(d[c])))
        .fold(f32::MIN, f32::max)
        + shift
}

/// `cargo test --release x4_bench_print -- --ignored --nocapture`.
/// Old (general lookup) against new over 16 MP of densities; best of
/// three passes, because other builds share the machine.
#[test]
#[ignore]
fn x4_bench_print() {
    use std::hint::black_box;
    use std::time::Instant;

    const N: usize = 16_777_216;
    let mut state = 0x9e37_79b9u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let px: Vec<[f32; 3]> = (0..N)
        .map(|_| [next() * 1.6 - 0.3, next() * 1.6 - 0.3, next() * 1.6 - 0.3])
        .collect();
    let lut = CurveLut::new(&levels(), &Settings::default());
    let mut old = 0.0f32;
    let mut new = 0.0f32;
    let mut dt_old = f64::INFINITY;
    let mut dt_new = f64::INFINITY;
    for _ in 0..3 {
        let t = Instant::now();
        for p in &px {
            old += apply_rgb_reference(&lut, *p)[1];
        }
        dt_old = dt_old.min(t.elapsed().as_secs_f64());
        let t = Instant::now();
        for p in &px {
            new += lut.apply_rgb(*p)[1];
        }
        dt_new = dt_new.min(t.elapsed().as_secs_f64());
    }
    for (label, dt, acc) in [("old", dt_old, old), ("new", dt_new, new)] {
        println!(
            "{label}: {:.1} ms for 16 MP ({:.2} ns/px) [{:e}]",
            dt * 1e3,
            dt * 1e9 / N as f64,
            black_box(acc)
        );
    }
    println!("speedup x{:.2}", dt_old / dt_new);
}

// ---- module-boundary contract tests -----------------------------------

fn tone_tables() -> [Vec<f32>; 3] {
    std::array::from_fn(|_| vec![0.0; LUT_SIZE])
}

#[test]
#[should_panic(expected = "tone channel 1")]
fn with_rejects_short_tone_channel() {
    let mut tone = tone_tables();
    tone[1] = vec![0.0; LUT_SIZE - 1];
    let _ = CurveLut::with(tone, vec![0.0; LUT_SIZE], (0.0, 2.5));
}

#[test]
#[should_panic(expected = "profile has 1 entries")]
fn with_rejects_short_profile() {
    let _ = CurveLut::with(tone_tables(), vec![0.0], (0.0, 2.5));
}

#[test]
#[should_panic(expected = "lo < hi")]
fn with_rejects_empty_view() {
    let _ = CurveLut::with(tone_tables(), vec![0.0; LUT_SIZE], (1.0, 1.0));
}

#[test]
#[should_panic(expected = "lo < hi")]
fn with_rejects_reversed_view() {
    let _ = CurveLut::with(tone_tables(), vec![0.0; LUT_SIZE], (2.5, 0.0));
}

#[test]
#[should_panic(expected = "at least 2")]
fn sample_rejects_no_points() {
    let _ = CurveLut::negative_view().sample(0);
}

#[test]
#[should_panic(expected = "at least 2")]
fn sample_rejects_a_single_point() {
    let _ = CurveLut::negative_view().sample(1);
}

#[test]
fn sample_two_points_spans_the_view() {
    let s = CurveLut::negative_view().sample(2);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0][0], 0.0);
    assert_eq!(s[1][0], 1.0);
}

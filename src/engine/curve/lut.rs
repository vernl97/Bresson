//! The baked print lookup tables ([`CurveLut`]) and the HDR gain table.

use crate::engine::color;
use crate::engine::settings::{ImageType, Settings};

use super::levels::{
    ChannelCurve, LUT_DMAX, LUT_DMIN, LUT_SIZE, Levels, PROFILE_XMAX, PROFILE_XMIN, rgb_tone,
    tone_curve,
};
use super::profiles::profile;

/// Lookup tables of the print: per channel, density above base → print
/// tone before the tone profile; then the profile, shared by the channels
/// and applied hue-preservingly ([`CurveLut::apply_rgb`]).
#[derive(Clone)]
pub struct CurveLut {
    /// Per channel: density → print tone, by [`lut_density`].
    pub tone: [Vec<f32>; 3],
    /// Print tone → encoded positive, by [`profile_x`]. Identity for
    /// already positive scans and the unconverted view.
    pub profile: Vec<f32>,
    /// Each channel through the profile alone (0..1): the neutral curves.
    pub lut: [Vec<f32>; 3],
    /// Density span shown by [`CurveLut::sample`].
    view: (f64, f64),
}

/// Strong tone adjustments must never fold a table back.
fn monotonic(v: &mut [f32]) {
    if v[v.len() - 1] >= v[0] {
        for i in 1..v.len() {
            v[i] = v[i].max(v[i - 1]);
        }
    } else {
        for i in 1..v.len() {
            v[i] = v[i].min(v[i - 1]);
        }
    }
}

/// The one interpolation behind [`lerp_table`], [`lerp_lut`] and
/// [`lerp_lut_arr`]: clamp `x` to `max`, take the lower index capped at
/// `last`, and lerp. Callers pass `max`/`last` derived from the slice
/// length (general tables) or as `LUT_SIZE` constants (print tables), so
/// the arithmetic — and every result bit — is identical either way, and
/// the constant bounds fold into immediates once inlined at the LUT
/// call sites.
#[inline(always)]
fn lerp_bounded(v: &[f32], x: f32, max: f32, last: usize) -> f32 {
    let x = x.clamp(0.0, max);
    let i = (x as usize).min(last);
    v[i] + (v[i + 1] - v[i]) * (x - i as f32)
}

#[inline]
pub(super) fn lerp_table(v: &[f32], x: f32) -> f32 {
    lerp_bounded(v, x, (v.len() - 1) as f32, v.len() - 2)
}

/// [`lerp_table`] for the 8192-entry print tables, whose length is a
/// constant: the clamp bound and the index limit are passed as constants
/// instead of being reloaded from the slice's metadata on every lookup.
#[inline(always)]
fn lerp_lut(v: &[f32], x: f32) -> f32 {
    lerp_bounded(v, x, (LUT_SIZE - 1) as f32, LUT_SIZE - 2)
}

/// [`lerp_table`] on a fixed-size table, with the constant bounds of a
/// `LUT_SIZE` slice: same clamp, index and interpolation, bit for bit.
#[inline(always)]
fn lerp_lut_arr(v: &[f32; LUT_SIZE], x: f32) -> f32 {
    lerp_bounded(v, x, (LUT_SIZE - 1) as f32, LUT_SIZE - 2)
}

/// A frame's print tables as fixed-size arrays, for the per-pixel loop:
/// taken once per frame, they remove the bounds checks and the slice
/// metadata reloads from every lookup. Bit-identical to [`CurveLut`]'s own
/// methods.
#[derive(Clone, Copy)]
pub struct CurveLutRef<'a> {
    tone: [&'a [f32; LUT_SIZE]; 3],
    profile: &'a [f32; LUT_SIZE],
}

impl CurveLutRef<'_> {
    /// See [`CurveLut::apply_rgb`].
    #[inline(always)]
    pub fn apply_rgb(&self, d: [f32; 3]) -> [f32; 3] {
        let x: [f32; 3] =
            std::array::from_fn(|c| lerp_lut_arr(self.tone[c], CurveLut::index(d[c])));
        rgb_tone(x, |v| lerp_lut_arr(self.profile, profile_index(v))).map(|v| v.clamp(0.0, 1.0))
    }

    /// See [`CurveLut::apply_rgb_shifted`].
    #[inline(always)]
    pub fn apply_rgb_shifted(&self, d: [f32; 3], shift: f32) -> [f32; 3] {
        let x: [f32; 3] =
            std::array::from_fn(|c| lerp_lut_arr(self.tone[c], CurveLut::index(d[c])) + shift);
        rgb_tone(x, |v| lerp_lut_arr(self.profile, profile_index(v))).map(|v| v.clamp(0.0, 1.0))
    }

    /// See [`CurveLut::max_print_tone`].
    #[inline(always)]
    pub fn max_print_tone(&self, d: [f32; 3], shift: f32) -> f32 {
        (0..3)
            .map(|c| lerp_lut_arr(self.tone[c], CurveLut::index(d[c])))
            .fold(f32::MIN, f32::max)
            + shift
    }
}

impl CurveLut {
    pub fn new(l: &Levels, s: &Settings) -> Self {
        let tone = std::array::from_fn(|c| {
            let cc = ChannelCurve::new(l, s, c);
            let mut v: Vec<f32> = (0..LUT_SIZE)
                .map(|i| cc.print_tone(lut_density(i)) as f32)
                .collect();
            monotonic(&mut v);
            v
        });
        let profile = if s.image_type == ImageType::EditOnly {
            identity_profile()
        } else {
            let (_, knots) = profile(s.tone_profile);
            let mut v: Vec<f32> = (0..LUT_SIZE)
                .map(|i| tone_curve(&knots, profile_x(i)) as f32)
                .collect();
            monotonic(&mut v);
            v
        };
        let view = if s.image_type == ImageType::EditOnly {
            (0.0, 2.5)
        } else {
            let lo = l.iter().map(|c| c.lo).fold(f64::MAX, f64::min);
            let hi = l.iter().map(|c| c.hi).fold(f64::MIN, f64::max);
            let pad = (hi - lo) * 0.1;
            (lo - pad, hi + pad)
        };
        Self::with(tone, profile, view)
    }

    /// The unconverted negative as scanned: base at 0.97 linear.
    pub fn negative_view() -> Self {
        let tone = std::array::from_fn(|_| {
            (0..LUT_SIZE)
                .map(|i| color::srgb_encode(0.97 * 10f32.powf(-lut_density(i) as f32)))
                .collect()
        });
        Self::with(tone, identity_profile(), (0.0, 2.5))
    }

    fn with(tone: [Vec<f32>; 3], profile: Vec<f32>, view: (f64, f64)) -> Self {
        let lut = std::array::from_fn(|c| {
            tone[c]
                .iter()
                .map(|&x| lerp_table(&profile, profile_index(x)).clamp(0.0, 1.0))
                .collect()
        });
        Self {
            tone,
            profile,
            lut,
            view,
        }
    }

    /// The tables as fixed-size arrays ([`CurveLutRef`]): take this once
    /// before a frame's per-pixel loop.
    #[inline]
    pub fn tables(&self) -> CurveLutRef<'_> {
        let tone = std::array::from_fn(|c| {
            <&[f32; LUT_SIZE]>::try_from(self.tone[c].as_slice()).expect("a LUT_SIZE table")
        });
        let profile =
            <&[f32; LUT_SIZE]>::try_from(self.profile.as_slice()).expect("a LUT_SIZE table");
        CurveLutRef { tone, profile }
    }

    #[inline]
    pub(super) fn index(d: f32) -> f32 {
        (d - LUT_DMIN as f32) / (LUT_DMAX - LUT_DMIN) as f32 * (LUT_SIZE - 1) as f32
    }

    /// One channel through the profile alone: exact for neutrals.
    #[inline]
    pub fn apply(&self, c: usize, d: f32) -> f32 {
        lerp_lut(&self.lut[c], Self::index(d))
    }

    /// The print of a density triplet: each channel's print tone, then the
    /// tone profile, hue-preservingly ([`rgb_tone`]).
    #[cfg(test)]
    #[inline(always)]
    pub fn apply_rgb(&self, d: [f32; 3]) -> [f32; 3] {
        self.tables().apply_rgb(d)
    }

    /// [`Self::apply_rgb`] with every channel's print tone moved by `shift`
    /// before the profile: local print time ([`PRINT_TONE_PER_STOP`]).
    #[cfg(test)]
    #[inline(always)]
    pub fn apply_rgb_shifted(&self, d: [f32; 3], shift: f32) -> [f32; 3] {
        self.tables().apply_rgb_shifted(d, shift)
    }

    /// The print tone that decides a colour's brightness through the
    /// profile: its largest channel ([`rgb_tone`]), moved by `shift`.
    #[cfg(test)]
    #[inline]
    pub fn max_print_tone(&self, d: [f32; 3], shift: f32) -> f32 {
        self.tables().max_print_tone(d, shift)
    }

    /// The HDR gain table over the profile's print tones ([`hdr_gain`]).
    pub fn hdr_gain_table(&self) -> Vec<f32> {
        hdr_gain(&self.profile)
    }

    /// The linear-light gain of print tone `x` in a [`Self::hdr_gain_table`].
    #[inline]
    pub fn gain_at(table: &[f32], x: f32) -> f32 {
        lerp_table(table, profile_index(x))
    }

    /// Curves sampled for display: x 0..1 across the analysed density span
    /// (thin to dense), y per channel.
    pub fn sample(&self, n: usize) -> Vec<[f32; 4]> {
        (0..n)
            .map(|i| {
                let t = i as f64 / (n - 1) as f64;
                let d = (self.view.0 + t * (self.view.1 - self.view.0)) as f32;
                [
                    t as f32,
                    self.apply(0, d),
                    self.apply(1, d),
                    self.apply(2, d),
                ]
            })
            .collect()
    }
}

fn lut_density(i: usize) -> f64 {
    LUT_DMIN + i as f64 / (LUT_SIZE - 1) as f64 * (LUT_DMAX - LUT_DMIN)
}

/// Print tone at entry `i` of the profile table.
fn profile_x(i: usize) -> f64 {
    PROFILE_XMIN + i as f64 / (LUT_SIZE - 1) as f64 * (PROFILE_XMAX - PROFILE_XMIN)
}

#[inline]
fn profile_index(x: f32) -> f32 {
    (x - PROFILE_XMIN as f32) / (PROFILE_XMAX - PROFILE_XMIN) as f32 * (LUT_SIZE - 1) as f32
}

/// Encoded print value above which an HDR rendition leaves the paper's
/// shoulder: below it, HDR and SDR are the same print.
pub(super) const HDR_KNEE: f32 = 0.75;
/// Stops above paper white an HDR rendition can reach.
pub(super) const HDR_HEADROOM: f32 = 2.0;

/// Linear-light gain from the SDR print to its HDR rendition, per entry of
/// the profile table `sdr` (encoded values by [`profile_x`]). The HDR print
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

fn identity_profile() -> Vec<f32> {
    (0..LUT_SIZE).map(|i| profile_x(i) as f32).collect()
}

/// Slice X4: reference copies of the print lookups, bit-identity against
/// them, and an ignored micro-benchmark of old against new.
#[cfg(test)]
mod x4_tests {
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
}

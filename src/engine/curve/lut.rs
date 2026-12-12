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

#[inline]
pub(super) fn lerp_table(v: &[f32], x: f32) -> f32 {
    let x = x.clamp(0.0, (v.len() - 1) as f32);
    let i = (x as usize).min(v.len() - 2);
    let t = x - i as f32;
    v[i] + (v[i + 1] - v[i]) * t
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

    #[inline]
    pub(super) fn index(d: f32) -> f32 {
        (d - LUT_DMIN as f32) / (LUT_DMAX - LUT_DMIN) as f32 * (LUT_SIZE - 1) as f32
    }

    /// One channel through the profile alone: exact for neutrals.
    #[inline]
    pub fn apply(&self, c: usize, d: f32) -> f32 {
        lerp_table(&self.lut[c], Self::index(d))
    }

    /// The print of a density triplet: each channel's print tone, then the
    /// tone profile, hue-preservingly ([`rgb_tone`]).
    #[inline]
    pub fn apply_rgb(&self, d: [f32; 3]) -> [f32; 3] {
        let x: [f32; 3] = std::array::from_fn(|c| lerp_table(&self.tone[c], Self::index(d[c])));
        rgb_tone(x, |v| lerp_table(&self.profile, profile_index(v))).map(|v| v.clamp(0.0, 1.0))
    }

    /// [`Self::apply_rgb`] with every channel's print tone moved by `shift`
    /// before the profile: local print time ([`PRINT_TONE_PER_STOP`]).
    #[inline]
    pub fn apply_rgb_shifted(&self, d: [f32; 3], shift: f32) -> [f32; 3] {
        let x: [f32; 3] =
            std::array::from_fn(|c| lerp_table(&self.tone[c], Self::index(d[c])) + shift);
        rgb_tone(x, |v| lerp_table(&self.profile, profile_index(v))).map(|v| v.clamp(0.0, 1.0))
    }

    /// The print tone that decides a colour's brightness through the
    /// profile: its largest channel ([`rgb_tone`]), moved by `shift`.
    #[inline]
    pub fn max_print_tone(&self, d: [f32; 3], shift: f32) -> f32 {
        (0..3)
            .map(|c| lerp_table(&self.tone[c], Self::index(d[c])))
            .fold(f32::MIN, f32::max)
            + shift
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
pub const HDR_KNEE: f32 = 0.75;
/// Stops above paper white an HDR rendition can reach.
pub const HDR_HEADROOM: f32 = 2.0;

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

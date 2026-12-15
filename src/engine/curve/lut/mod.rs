//! The baked print lookup tables ([`CurveLut`]) and the HDR gain table.

mod hdr;

#[cfg(test)]
mod tests;

use std::sync::{Arc, OnceLock};

use crate::engine::color;
use crate::engine::settings::{ImageType, Settings, ToneProfile};

use super::levels::{
    ChannelCurve, LUT_DMAX, LUT_DMIN, LUT_SIZE, Levels, PROFILE_XMAX, PROFILE_XMIN, ToneCurve,
    rgb_tone,
};
use super::profiles::profile;

pub use hdr::hdr_gain;

/// One fixed-size table behind an `Arc`: cloning a [`CurveLut`] (one per
/// preview update, Roll clone, before/after view) then only bumps refcounts
/// instead of copying 128 KB of tables.
pub type Table = Arc<[f32]>;

/// Lookup tables of the print: per channel, density above base → print
/// tone before the tone profile; then the profile, shared by the channels
/// and applied hue-preservingly ([`CurveLut::apply_rgb`]).
#[derive(Clone)]
pub struct CurveLut {
    /// Per channel: density → print tone, by [`lut_density`].
    pub tone: [Table; 3],
    /// Print tone → encoded positive, by [`profile_x`]. Identity for
    /// already positive scans and the unconverted view.
    pub profile: Table,
    /// Each channel through the profile alone (0..1): the neutral curves.
    pub lut: [Table; 3],
    /// Density span shown by [`CurveLut::sample`].
    view: (f64, f64),
    /// Which tone profile the table was built from, so the HDR gain table
    /// can be served from the per-profile cache.
    profile_key: Option<ToneProfile>,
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
        let tone: [Vec<f32>; 3] = std::array::from_fn(|c| {
            let cc = ChannelCurve::new(l, s, c);
            let mut v: Vec<f32> = (0..LUT_SIZE)
                .map(|i| cc.print_tone(lut_density(i)) as f32)
                .collect();
            monotonic(&mut v);
            v
        });
        let (profile, profile_key) = if s.image_type == ImageType::EditOnly {
            (identity_profile(), None)
        } else {
            (profile_table(s.tone_profile), Some(s.tone_profile))
        };
        let view = if s.image_type == ImageType::EditOnly {
            (0.0, 2.5)
        } else {
            let lo = l.iter().map(|c| c.lo).fold(f64::MAX, f64::min);
            let hi = l.iter().map(|c| c.hi).fold(f64::MIN, f64::max);
            let pad = (hi - lo) * 0.1;
            (lo - pad, hi + pad)
        };
        Self::with_key(tone, profile, view, profile_key)
    }

    /// The unconverted negative as scanned: base at 0.97 linear. The tables
    /// depend on nothing but the constants, so build them once and reuse.
    pub fn negative_view() -> Self {
        static VIEW: OnceLock<CurveLut> = OnceLock::new();
        VIEW.get_or_init(|| {
            let tone: [Vec<f32>; 3] = std::array::from_fn(|_| {
                (0..LUT_SIZE)
                    .map(|i| color::srgb_encode(0.97 * 10f32.powf(-lut_density(i) as f32)))
                    .collect()
            });
            Self::with(tone, identity_profile(), (0.0, 2.5))
        })
        .clone()
    }

    fn with(tone: [Vec<f32>; 3], profile: impl Into<Table>, view: (f64, f64)) -> Self {
        Self::with_key(tone, profile.into(), view, None)
    }

    fn with_key(
        tone: [Vec<f32>; 3],
        profile: Table,
        view: (f64, f64),
        profile_key: Option<ToneProfile>,
    ) -> Self {
        for (c, t) in tone.iter().enumerate() {
            assert_eq!(
                t.len(),
                LUT_SIZE,
                "CurveLut::with: tone channel {c} has {} entries, needs {LUT_SIZE}",
                t.len()
            );
        }
        assert_eq!(
            profile.len(),
            LUT_SIZE,
            "CurveLut::with: profile has {} entries, needs {LUT_SIZE}",
            profile.len()
        );
        assert!(
            view.0 < view.1,
            "CurveLut::with: view {:?} must satisfy lo < hi",
            view
        );
        let lut = std::array::from_fn(|c| {
            let v: Vec<f32> = tone[c]
                .iter()
                .map(|&x| lerp_table(&profile, profile_index(x)).clamp(0.0, 1.0))
                .collect();
            Table::from(v)
        });
        Self {
            tone: tone.map(Table::from),
            profile,
            lut,
            view,
            profile_key,
        }
    }

    /// The tables as fixed-size arrays ([`CurveLutRef`]): take this once
    /// before a frame's per-pixel loop.
    #[inline]
    pub fn tables(&self) -> CurveLutRef<'_> {
        let tone = std::array::from_fn(|c| {
            <&[f32; LUT_SIZE]>::try_from(&*self.tone[c]).expect("a LUT_SIZE table")
        });
        let profile = <&[f32; LUT_SIZE]>::try_from(&*self.profile).expect("a LUT_SIZE table");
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
        let Some(p) = self.profile_key else {
            return hdr_gain(&self.profile);
        };
        static GAINS: [OnceLock<Vec<f32>>; ToneProfile::ALL.len()] =
            [const { OnceLock::new() }; ToneProfile::ALL.len()];
        let idx = ToneProfile::ALL
            .iter()
            .position(|&q| q == p)
            .expect("every ToneProfile is in ALL");
        GAINS[idx]
            .get_or_init(|| hdr_gain(&profile_table(p)))
            .clone()
    }

    /// The linear-light gain of print tone `x` in a [`Self::hdr_gain_table`].
    #[inline]
    pub fn gain_at(table: &[f32], x: f32) -> f32 {
        lerp_table(table, profile_index(x))
    }

    /// Curves sampled for display: x 0..1 across the analysed density span
    /// (thin to dense), y per channel.
    pub fn sample(&self, n: usize) -> Vec<[f32; 4]> {
        assert!(n >= 2, "CurveLut::sample: n must be at least 2, got {n}");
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

fn profile_table(p: ToneProfile) -> Table {
    static TABLES: [OnceLock<Table>; ToneProfile::ALL.len()] =
        [const { OnceLock::new() }; ToneProfile::ALL.len()];
    let idx = ToneProfile::ALL
        .iter()
        .position(|&q| q == p)
        .expect("every ToneProfile is in ALL");
    TABLES[idx]
        .get_or_init(|| {
            let (_, knots) = profile(p);
            let curve = ToneCurve::new(&knots);
            let mut v: Vec<f32> = (0..LUT_SIZE)
                .map(|i| curve.at(profile_x(i)) as f32)
                .collect();
            monotonic(&mut v);
            Table::from(v)
        })
        .clone()
}

fn identity_profile() -> Table {
    static IDENTITY: OnceLock<Table> = OnceLock::new();
    IDENTITY
        .get_or_init(|| {
            Table::from(
                (0..LUT_SIZE)
                    .map(|i| profile_x(i) as f32)
                    .collect::<Vec<_>>(),
            )
        })
        .clone()
}

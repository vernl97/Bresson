//! Per-channel density ranges and the shaped/channel curves over them:
//! the neutral curve ([`ChannelLevels`]), the tone helpers, and the
//! per-channel curve ([`ChannelCurve`]) that settings produce.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::engine::color;
use crate::engine::settings::{ImageType, Settings};

use super::profiles::{KNOTS, profile};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelLevels {
    /// Shadow end: the thinnest image density, printed black.
    pub lo: f64,
    /// Highlight end: the densest image density, printed white.
    pub hi: f64,
    /// Median image density (sets the auto midtone placement).
    pub mid: f64,
    /// Bow of the channel's neutral curve against green (crossover): a grey
    /// at normalised green `x` has this channel's density at
    /// `lo + (hi − lo) · ((1 + bow) · x − bow · x²)`. 0 is a straight axis.
    #[serde(default)]
    pub bow: f64,
}

/// Largest bow: keeps the neutral curve monotone with slope ≥ ½ of the
/// straight line's at either end.
pub const MAX_BOW: f64 = 0.5;

impl ChannelLevels {
    /// Normalised density of a negative (0 = `lo` … 1 = `hi`) along the
    /// channel's neutral curve, so a grey has the same value in every
    /// channel. Straight beyond the ends, with the curve's end slopes.
    pub fn normalise(&self, d: f64) -> f64 {
        let y = (d - self.lo) / (self.hi - self.lo).max(1e-6);
        let q = self.bow.clamp(-MAX_BOW, MAX_BOW);
        if q.abs() < 1e-9 {
            y
        } else if y <= 0.0 {
            y / (1.0 + q)
        } else if y >= 1.0 {
            1.0 + (y - 1.0) / (1.0 - q)
        } else {
            // Root of q·x² − (1 + q)·x + y = 0 in 0..1.
            let b = 1.0 + q;
            2.0 * y / (b + (b * b - 4.0 * q * y).max(0.0).sqrt())
        }
    }

    /// Density at normalised `x` (the inverse of [`Self::normalise`]).
    pub fn density(&self, x: f64) -> f64 {
        let q = self.bow.clamp(-MAX_BOW, MAX_BOW);
        let y = if x <= 0.0 {
            x * (1.0 + q)
        } else if x >= 1.0 {
            1.0 + (x - 1.0) * (1.0 - q)
        } else {
            (1.0 + q) * x - q * x * x
        };
        self.lo + (self.hi - self.lo) * y
    }
}

pub type Levels = [ChannelLevels; 3];

/// Log exposure range of the paper between printed white and printed black
/// (ISO R ≈ 105, a grade-2 paper): the span print exposure and filtration
/// move along.
pub const PAPER_RANGE: f64 = 1.05;
/// Print tone (before the tone profile) one stop of print time moves: what
/// dodge & burn adds per stop, exactly as `print_exposure` does.
pub const PRINT_TONE_PER_STOP: f32 = (std::f64::consts::LOG10_2 / PAPER_RANGE) as f32;
/// One CC unit of printing filtration, in log exposure.
pub const CC: f64 = 0.01;

/// Density range the lookup tables cover.
pub const LUT_DMIN: f64 = -0.5;
pub const LUT_DMAX: f64 = 4.5;
pub const LUT_SIZE: usize = 8192;
/// Span of print tone (0 = black, 1 = white, before the tone profile)
/// the profile table covers; strong tone edits reach past 0..1.
pub const PROFILE_XMIN: f64 = -0.5;
pub const PROFILE_XMAX: f64 = 1.5;
/// Monotone cubic (Fritsch–Carlson) through the knots, continuing smoothly
/// towards black below 0 and towards paper white above 1. The slopes and
/// tangents depend only on the knots, so a table build computes them once
/// and evaluates all its samples through [`Self::at`].
pub(super) struct ToneCurve {
    k: [f64; KNOTS],
    h: f64,
    tangent: [f64; KNOTS],
}

impl ToneCurve {
    pub(super) fn new(k: &[f64; KNOTS]) -> Self {
        let h = 1.0 / (KNOTS - 1) as f64;
        let mut d = [0.0; KNOTS - 1];
        for i in 0..KNOTS - 1 {
            d[i] = (k[i + 1] - k[i]) / h;
        }
        let tangent = std::array::from_fn(|i| {
            if i == 0 {
                d[0]
            } else if i == KNOTS - 1 {
                d[KNOTS - 2]
            } else if d[i - 1] * d[i] <= 0.0 {
                0.0
            } else {
                2.0 / (1.0 / d[i - 1] + 1.0 / d[i])
            }
        });
        Self { k: *k, h, tangent }
    }

    pub(super) fn at(&self, x: f64) -> f64 {
        let k = &self.k;
        let h = self.h;
        if x <= 0.0 {
            let s = self.tangent[0].max(1e-6);
            return if k[0] > 1e-6 {
                k[0] * (s * x / k[0]).exp()
            } else {
                (s * x).max(0.0)
            };
        }
        if x >= 1.0 {
            let room = (1.0 - k[KNOTS - 1]).max(1e-6);
            let s = self.tangent[KNOTS - 1].max(1e-6);
            return 1.0 - room * (-s * (x - 1.0) / room).exp();
        }
        let i = ((x / h) as usize).min(KNOTS - 2);
        let t = (x - i as f64 * h) / h;
        let (m0, m1) = (self.tangent[i] * h, self.tangent[i + 1] * h);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * k[i]
            + (t3 - 2.0 * t2 + t) * m0
            + (-2.0 * t3 + 3.0 * t2) * k[i + 1]
            + (t3 - t2) * m1
    }
}

/// Power that leaves 0 and 1 in place and continues straight outside them.
fn pow_ext(x: f64, g: f64) -> f64 {
    if x <= 0.0 {
        x
    } else if x >= 1.0 {
        1.0 + (x - 1.0) * g
    } else {
        x.powf(g)
    }
}

/// Smooth bump on 0..1, zero at both ends and 1 at its peak `a / (a + 2)`.
/// Flat at 1, so a highlight bump leaves the white end's slope alone instead
/// of folding the brightest tones together. The peak normalisation depends
/// only on the exponent, so it is computed once per curve rather than at
/// every table entry.
#[derive(Debug, Clone, Copy)]
struct Bump {
    a: f64,
    max: f64,
}

impl Bump {
    /// Highlight bump; `range` 1..=10 widens it towards the midtones.
    fn new(range: f64) -> Self {
        let a = 2.0 + (11.0 - range.clamp(1.0, 10.0)) * 0.8;
        let peak = a / (a + 2.0);
        let max = peak.powf(a) * (1.0 - peak).powi(2);
        Self { a, max }
    }

    fn highlight(&self, x: f64) -> f64 {
        if x <= 0.0 || x >= 1.0 {
            return 0.0;
        }
        x.powf(self.a) * (1.0 - x).powi(2) / self.max
    }

    fn shadow(&self, x: f64) -> f64 {
        if x <= 0.0 || x >= 1.0 {
            return 0.0;
        }
        let y = 1.0 - x;
        if y <= 0.0 || y >= 1.0 {
            return 0.0;
        }
        y.powf(self.a) * (1.0 - y).powi(2) / self.max
    }
}

/// Steepest slope of [`Bump::highlight`] at `range`: an amount above its
/// reciprocal would fold the tone curve. Ranges repeat across channels and
/// settings, so memoise the 256-step scan.
fn bump_steepness(range: f64) -> f64 {
    static CACHE: OnceLock<Mutex<HashMap<u64, f64>>> = OnceLock::new();
    let key = range.to_bits();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock()
        && let Some(&v) = map.get(&key)
    {
        return v;
    }
    const N: usize = 256;
    let bump = Bump::new(range);
    let steepness = (0..N)
        .map(|i| {
            let (a, b) = (i as f64 / N as f64, (i + 1) as f64 / N as f64);
            (bump.highlight(b) - bump.highlight(a)).abs() * N as f64
        })
        .fold(0.0, f64::max);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, steepness);
    }
    steepness
}

/// A bump amount limited so the curve keeps a tenth of its slope.
fn unfolded(amount: f64, range: f64) -> f64 {
    if amount == 0.0 {
        return amount;
    }
    let max = 0.9 / bump_steepness(range);
    amount.clamp(-max, max)
}

/// Auto midtone gamma: moves the mean normalised median density towards
/// 0.5. Bright (high-key) frames may come down further than dark ones go
/// up, like a lab printer exposing for the frame's average density.
pub fn auto_gamma(l: &Levels) -> f64 {
    let m: f64 = (0..3).map(|c| l[c].normalise(l[c].mid)).sum::<f64>() / 3.0;
    if !(m > 0.0 && m < 1.0) {
        return 1.0;
    }
    (0.5f64.ln() / m.ln()).clamp(0.8, 1.6)
}

/// Everything one channel's curve depends on.
#[derive(Debug, Clone, Copy)]
pub(super) struct ChannelCurve {
    kind: ImageType,
    /// The analysed density range and neutral curve.
    levels: ChannelLevels,
    gamma: f64,
    /// Mid-tone colour gamma of this channel.
    mid_gamma: f64,
    whites: f64,
    blacks: f64,
    /// Lights / Darks bump amounts and their bumps.
    highlights: f64,
    shadows: f64,
    highlight_bump: Bump,
    shadow_bump: Bump,
    /// Highlight / shadow colour toning amounts and bumps.
    tone_high: f64,
    tone_shadow: f64,
    tone_high_bump: Bump,
    tone_shadow_bump: Bump,
    contrast: f64,
    /// Paper log exposure added (filtration, white balance, print time).
    exposure: f64,
}

impl ChannelCurve {
    pub(super) fn new(l: &Levels, s: &Settings, c: usize) -> Self {
        let (auto_tone, _) = profile(s.tone_profile);
        let kind = s.image_type;
        let auto = if auto_tone && kind == ImageType::Negative {
            auto_gamma(l)
        } else {
            1.0
        };
        let brightness = 2f64.powf(-(s.brightness as f64) / 50.0 * 0.7);
        let f = |v: f32| v as f64;
        // Mids, highlight and shadow toning per channel: + cyan / magenta /
        // yellow takes away red / green / blue.
        let (mid, high, shadow) = match c {
            0 => (s.mid_cyan, s.high_cyan, s.shadow_cyan),
            1 => (s.mid_tint, s.high_tint, s.shadow_tint),
            _ => (s.mid_temp, s.high_temp, s.shadow_temp),
        };
        let wb = [0.0, f(s.wb_tint), f(s.wb_temp)][c];
        let filtration = f(s.filtration[c]) + wb;
        Self {
            kind,
            levels: l[c],
            gamma: auto * brightness,
            mid_gamma: 2f64.powf(f(mid) / 75.0 * 0.5),
            whites: f(s.whites) - f(s.glow),
            blacks: f(s.blacks) + f(s.fade),
            // Lab Glow / Fade add to Lights / Darks, so keep both unfolded.
            highlights: unfolded(0.10 * (f(s.highlights) + f(s.glow) / 1.5) / 50.0, 5.0),
            shadows: unfolded(0.10 * (f(s.shadows) - f(s.fade) / 1.5) / 50.0, 5.0),
            highlight_bump: Bump::new(5.0),
            shadow_bump: Bump::new(5.0),
            tone_high: unfolded(-f(high) / 75.0 * 0.12, f(s.high_range)),
            tone_shadow: unfolded(-f(shadow) / 75.0 * 0.12, f(s.shadow_range)),
            tone_high_bump: Bump::new(f(s.high_range)),
            tone_shadow_bump: Bump::new(f(s.shadow_range)),
            // Reciprocal below 0, so −50 flattens as much as +50 steepens.
            contrast: if s.contrast >= 0.0 {
                1.0 + f(s.contrast) * 0.015
            } else {
                1.0 / (1.0 - f(s.contrast) * 0.015)
            },
            exposure: filtration * CC - f(s.print_exposure) * std::f64::consts::LOG10_2,
        }
    }

    /// Normalised density: 0 prints black, 1 prints white.
    pub(super) fn normalised(&self, d: f64) -> f64 {
        match self.kind {
            ImageType::Negative => self.levels.normalise(d),
            ImageType::Positive => 1.0 - self.levels.normalise(d),
            // Already positive: d is −log10 of the linear value.
            ImageType::EditOnly => color::srgb_encode(10f64.powf(-d) as f32) as f64,
        }
    }

    /// Shaped tone before the paper (1 = white).
    pub(super) fn tone(&self, d: f64) -> f64 {
        let mut x = self.normalised(d);
        // A straight line pinned at black by Whites and at white by Blacks;
        // at least a tenth of the slope is kept, so it can never invert.
        let slope = (1.0 + self.whites * 0.006 - self.blacks * 0.004).max(0.1);
        x = x * slope + self.blacks * 0.004;
        x = pow_ext(x, self.gamma * self.mid_gamma);
        if self.highlights != 0.0 {
            x += self.highlights * self.highlight_bump.highlight(x);
        }
        if self.shadows != 0.0 {
            x += self.shadows * self.shadow_bump.shadow(x);
        }
        if self.tone_high != 0.0 {
            x += self.tone_high * self.tone_high_bump.highlight(x);
        }
        if self.tone_shadow != 0.0 {
            x += self.tone_shadow * self.tone_shadow_bump.shadow(x);
        }
        0.5 + (x - 0.5) * self.contrast
    }

    /// Paper log exposure (0 = white … `PAPER_RANGE` = black).
    pub(super) fn exposure(&self, d: f64) -> f64 {
        (1.0 - self.tone(d)) * PAPER_RANGE + self.exposure
    }

    /// Print tone before the tone profile (1 = white).
    pub(super) fn print_tone(&self, d: f64) -> f64 {
        1.0 - self.exposure(d) / PAPER_RANGE
    }
}

/// A tone curve `f` applied to a colour as Lightroom applies a master
/// curve (the DNG spec's RGBTone): to the largest and the smallest channel,
/// with the middle one kept at its place between them. A grey gets `f`
/// exactly; a colour keeps its hue where curving each channel on its own
/// would crush the weak channels in a toe or shoulder and pull it towards
/// a primary.
#[inline(always)]
pub(super) fn rgb_tone(x: [f32; 3], f: impl Fn(f32) -> f32) -> [f32; 3] {
    let (hi, lo) = if x[0] >= x[1] { (0, 1) } else { (1, 0) };
    let (hi, mid, lo) = if x[2] > x[hi] {
        (2, hi, lo)
    } else if x[2] < x[lo] {
        (hi, lo, 2)
    } else {
        (hi, 2, lo)
    };
    let ohi = f(x[hi]);
    let olo = f(x[lo]);
    let span = x[hi] - x[lo];
    let mid_v = if span > 1e-6 {
        olo + (ohi - olo) * (x[mid] - x[lo]) / span
    } else {
        ohi
    };
    let mut o = [0.0f32; 3];
    o[hi] = ohi;
    o[lo] = olo;
    o[mid] = mid_v;
    o
}

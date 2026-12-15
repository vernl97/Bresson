//! The per-channel curve that settings produce: normalised density through
//! the neutral curve, tone shaping, and print exposure.

use crate::engine::color;
use crate::engine::settings::{ImageType, Settings};

use super::super::profiles::profile;
use super::bump::{Bump, unfolded};
use super::neutral::{ChannelLevels, Levels, auto_gamma};
use super::{CC, PAPER_RANGE};

/// Everything one channel's curve depends on.
#[derive(Debug, Clone, Copy)]
pub(in crate::engine::curve) struct ChannelCurve {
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
    pub(in crate::engine::curve) fn new(l: &Levels, s: &Settings, c: usize) -> Self {
        let (auto_tone, _) = profile(s.tone_profile);
        let kind = s.image_type;
        let auto = if auto_tone && kind == ImageType::Negative {
            auto_gamma(l)
        } else {
            1.0
        };
        let brightness = 2f64.powf(-(s.brightness as f64) / 50.0 * 0.7);
        let f = |v: f32| v as f64;
        // Master, mids, highlight and shadow toning per channel: + cyan /
        // magenta / yellow takes away red / green / blue. Saturation scales
        // the tint around the range's mean, keeping its neutral brightness
        // fixed.
        let master = saturated(
            [f(s.master_cyan), f(s.master_tint), f(s.master_temp)],
            f(s.master_sat),
        );
        let mids = saturated([f(s.mid_cyan), f(s.mid_tint), f(s.mid_temp)], f(s.mid_sat));
        let highs = saturated(
            [f(s.high_cyan), f(s.high_tint), f(s.high_temp)],
            f(s.high_sat),
        );
        let shadows = saturated(
            [f(s.shadow_cyan), f(s.shadow_tint), f(s.shadow_temp)],
            f(s.shadow_sat),
        );
        let (mid, high, shadow) = (mids[c], highs[c], shadows[c]);
        let wb = [0.0, f(s.wb_tint), f(s.wb_temp)][c];
        let filtration = f(s.filtration[c]) + master[c] + wb;
        Self {
            kind,
            levels: l[c],
            gamma: auto * brightness,
            mid_gamma: 2f64.powf(mid / 75.0 * 0.5),
            whites: f(s.whites) - f(s.glow),
            blacks: f(s.blacks) + f(s.fade),
            // Lab Glow / Fade add to Lights / Darks, so keep both unfolded.
            highlights: unfolded(0.10 * (f(s.highlights) + f(s.glow) / 1.5) / 50.0, 5.0),
            shadows: unfolded(0.10 * (f(s.shadows) - f(s.fade) / 1.5) / 50.0, 5.0),
            highlight_bump: Bump::new(5.0),
            shadow_bump: Bump::new(5.0),
            tone_high: unfolded(-high / 75.0 * 0.12, f(s.high_range)),
            tone_shadow: unfolded(-shadow / 75.0 * 0.12, f(s.shadow_range)),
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
    pub(in crate::engine::curve) fn normalised(&self, d: f64) -> f64 {
        match self.kind {
            ImageType::Negative => self.levels.normalise(d),
            ImageType::Positive => 1.0 - self.levels.normalise(d),
            // Already positive: d is −log10 of the linear value.
            ImageType::EditOnly => color::srgb_encode(10f64.powf(-d) as f32) as f64,
        }
    }

    /// Shaped tone before the paper (1 = white).
    pub(in crate::engine::curve) fn tone(&self, d: f64) -> f64 {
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
    pub(in crate::engine::curve) fn exposure(&self, d: f64) -> f64 {
        (1.0 - self.tone(d)) * PAPER_RANGE + self.exposure
    }

    /// Print tone before the tone profile (1 = white).
    pub(in crate::engine::curve) fn print_tone(&self, d: f64) -> f64 {
        1.0 - self.exposure(d) / PAPER_RANGE
    }
}

/// Scale a range's cyan / magenta / yellow tint around its mean, in percent:
/// -100 removes the tint, +100 doubles its chroma. The mean stays put so the
/// range's brightness does not change; each channel stays within ±150 CC so
/// extreme combinations remain bounded.
fn saturated(cmy: [f64; 3], saturation: f64) -> [f64; 3] {
    if saturation == 0.0 {
        return cmy;
    }
    let factor = (1.0 + saturation / 100.0).clamp(0.0, 2.0);
    let mean = (cmy[0] + cmy[1] + cmy[2]) / 3.0;
    cmy.map(|v| (mean + (v - mean) * factor).clamp(-150.0, 150.0))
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

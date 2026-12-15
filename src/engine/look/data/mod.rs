//! The measured look tables (`assets/looks.json`) and the [`Look`] prepared
//! from them for one settings state.
//!
//! `load` parses the embedded tables, `grid` is the trilinear hue /
//! saturation / value interpolation they are evaluated with, the four-wide
//! NEON evaluation is in `neon` and `neon_full`, and `tests` holds the
//! bit-identity reference checks.

mod grid;
mod load;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "aarch64")]
mod neon_full;
#[cfg(test)]
mod tests;

use super::super::color::{hsv_to_rgb, rgb_to_hsv, wrap_deg};
use super::super::settings::Settings;

use grid::{grid_at, grid_sum, node_weights};
use load::looks;

pub(super) use load::data;

const HUES: usize = 24;
const SATS: usize = 5;
const VALUES: usize = 8;
/// Entries of a look's hue / saturation / value map.
const GRID: usize = HUES * SATS * VALUES;

pub(super) struct LookData {
    /// Largest amount (strength) the look supports.
    max_amount: f32,
    /// Encoded output of each channel for a grey of value 0, 0.1 … 1.
    grey: [[f32; 11]; 3],
    /// `[hue * SATS * VALUES + saturation * VALUES + value]` →
    /// [hue shift (degrees), saturation scale, value shift, 0]. Flat,
    /// fixed-size and four lanes wide so the per-pixel trilinear lookup
    /// walks one contiguous table and loads each corner as one register.
    grid: Box<[[f32; 4]; GRID]>,
    /// Chroma scale of saturation levels 1..=10 (level 5 = 1).
    saturation: [f32; 10],
}

/// A look as the GPU preview needs it: the hue / saturation / value map
/// flattened as `[hue][saturation][value]` (xyz = hue shift, saturation
/// scale, value shift) and the grey curves.
pub struct LookTables {
    /// Borrowed from the embedded static table: no allocation per view.
    pub grid: &'static [[f32; 4]],
    pub grey: [[f32; 11]; 3],
}

/// Map size the GPU preview indexes with: hues, saturations, values.
pub const LOOK_GRID: [usize; 3] = [HUES, SATS, VALUES];

/// How a pixel goes through the look, decided once when the look is
/// prepared so the per-pixel code has one dispatch instead of three tests.
#[derive(Clone, Copy)]
enum Mode {
    /// Nothing changes.
    Identity,
    /// Only the saturation level (skin easing included).
    Sat,
    /// The saturation level and the hue / saturation / value map at
    /// strength `k`.
    Full { data: &'static LookData, k: f32 },
}

/// A prepared look (strength and saturation folded in).
#[derive(Clone, Copy)]
pub struct Look {
    data: Option<&'static LookData>,
    k: f32,
    saturation: f32,
    /// At saturation level 5 the skin easing is the identity.
    unit_sat: bool,
    identity: bool,
    mode: Mode,
}

impl Look {
    pub fn new(s: &Settings) -> Self {
        let mono = s.is_monochrome();
        let data = if mono { None } else { data(s.lut) };
        let k = data
            .map(|d| (s.lut_strength / 100.0).clamp(0.0, d.max_amount))
            .unwrap_or(0.0);
        // Without a look, saturation follows the looks' average levels.
        let level = s.post_saturation.clamp(1, 10) as usize - 1;
        let saturation = if mono {
            1.0
        } else {
            match data {
                Some(d) => d.saturation[level],
                None => {
                    let all = looks();
                    all.values().map(|d| d.saturation[level]).sum::<f32>() / all.len() as f32
                }
            }
        };
        let identity = k == 0.0 && (saturation - 1.0).abs() < 1e-6;
        let mode = match data.filter(|_| k > 0.0) {
            Some(d) => Mode::Full { data: d, k },
            None if identity => Mode::Identity,
            None => Mode::Sat,
        };
        Self {
            data,
            k,
            saturation,
            unit_sat: saturation == 1.0,
            identity,
            mode,
        }
    }

    /// Strength, saturation and whether the look changes anything.
    pub fn params(&self) -> (f32, f32, bool) {
        (self.k, self.saturation, self.identity)
    }

    /// The look's tables, when one is selected.
    pub fn tables(&self) -> Option<LookTables> {
        let d = self.data?;
        Some(LookTables {
            grid: &d.grid[..],
            grey: d.grey,
        })
    }

    /// Apply to an encoded positive MelissaRGB pixel.
    #[inline(always)]
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        match self.mode {
            Mode::Identity => c,
            Mode::Sat => self.saturation_only(c),
            Mode::Full { data, k } => self.full(c, data, k),
        }
    }

    /// Only the saturation level: hue and value are kept.
    #[inline(always)]
    fn saturation_only(&self, c: [f32; 3]) -> [f32; 3] {
        let (h, s, v) = rgb_to_hsv([
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        ]);
        let sat = self.sat_scale(h, s);
        hsv_to_rgb(h, (s * sat).min(1.0), v)
    }

    /// The saturation level and the hue / saturation / value map.
    #[inline(always)]
    fn full(&self, c: [f32; 3], d: &'static LookData, k: f32) -> [f32; 3] {
        let (h, s, v) = rgb_to_hsv([
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        ]);
        let sat = self.sat_scale(h, s);
        // Hue / saturation / value map.
        let hp = wrap_deg(h) / 360.0 * HUES as f32;
        let hi = (hp as usize) % HUES;
        let ht = hp - hp.floor();
        // The two saturation and the two value nodes depend on the pixel but
        // not on the hue, so their weights are found once for the four
        // hue × saturation × value corners of each hue row.
        let [(s0, sw0), (_, sw1)] = node_weights(s, SATS);
        let [(v0, vw0), (_, vw1)] = node_weights(v, VALUES);
        // The next hue row wraps, and the four corners' flat offsets follow
        // from the node indices: the row is contiguous in `value`.
        let hi1 = if hi + 1 == HUES { 0 } else { hi + 1 };
        let b00 = grid_at(hi, s0, v0);
        let b10 = grid_at(hi1, s0, v0);
        // The accumulation order is the loop order, so the sum is
        // bit-identical to the general trilinear walk.
        let [dh, ds, dv, _] = grid_sum(&d.grid, b00, b10, ht, [sw0, sw1], [vw0, vw1]);
        // Grey curves: their mean sets the tone, their spread the tint. The
        // value is the same for all three, so its nodes are found once.
        let [(gi, ga), (gj, gb)] = node_weights(v, 11);
        let grey: [f32; 3] = std::array::from_fn(|c| d.grey[c][gi] * ga + d.grey[c][gj] * gb);
        let gv = (grey[0] + grey[1] + grey[2]) / 3.0;
        let v2 = v + (gv + dv - v) * k;
        let s2 = (s * (1.0 + (ds - 1.0) * k) * sat).clamp(0.0, 1.0);
        let mut o = hsv_to_rgb(h + dh * k, s2, v2.clamp(0.0, 1.0));
        for c in 0..3 {
            o[c] += (grey[c] - gv) * (1.0 - s) * k;
        }
        o
    }

    /// [`skin_kept`] for a pixel, skipping its maths at saturation level 5
    /// where it is the identity (a non-finite hue or saturation would turn
    /// it into NaN, so those still go through it).
    #[inline(always)]
    fn sat_scale(&self, h: f32, s: f32) -> f32 {
        if self.unit_sat && h.is_finite() && s.is_finite() {
            1.0
        } else {
            skin_kept(h, s, self.saturation)
        }
    }
}

/// The saturation scale `sat` for a colour of hue `h` (degrees) and
/// saturation `s`, eased back to 1 on skin tones, like the Frontier's
/// Bright Mode: primaries get more (or less) colour, faces keep theirs.
/// Skin: orange hues (about 5–45°) of low to middle saturation.
#[inline]
fn skin_kept(h: f32, s: f32, sat: f32) -> f32 {
    let dh = (wrap_deg(h - 25.0 + 180.0) - 180.0).abs();
    let hue = (1.0 - dh / 20.0).clamp(0.0, 1.0);
    let chroma = ((0.75 - s) / 0.25).clamp(0.0, 1.0);
    let skin = hue * hue * (3.0 - 2.0 * hue) * chroma;
    sat + (1.0 - sat) * skin
}

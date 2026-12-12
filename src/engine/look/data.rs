//! The measured look tables (`assets/looks.json`) and the [`Look`] prepared
//! from them for one settings state.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::super::color::{hsv_to_rgb, rgb_to_hsv};
use super::super::settings::{Lut, Settings};

const HUES: usize = 24;
const SATS: usize = 5;
const VALUES: usize = 8;

#[derive(Deserialize)]
pub(super) struct LookData {
    /// Largest amount (strength) the look supports.
    max_amount: f32,
    /// Encoded output of each channel for a grey of value 0, 0.1 … 1.
    grey: [[f32; 11]; 3],
    /// `[hue][saturation][value]` → [hue shift (degrees), saturation
    /// scale, value shift].
    grid: Vec<Vec<Vec<[f32; 3]>>>,
    /// Chroma scale of saturation levels 1..=10 (level 5 = 1).
    saturation: [f32; 10],
}

#[derive(Deserialize)]
struct LooksFile {
    looks: HashMap<String, LookData>,
}

fn looks() -> &'static HashMap<String, LookData> {
    static L: OnceLock<HashMap<String, LookData>> = OnceLock::new();
    L.get_or_init(|| {
        let f: LooksFile = serde_json::from_str(include_str!("../../../assets/looks.json"))
            .expect("assets/looks.json");
        for (name, l) in &f.looks {
            assert!(
                l.grid.len() == HUES
                    && l.grid
                        .iter()
                        .all(|h| h.len() == SATS && h.iter().all(|s| s.len() == VALUES)),
                "look {name}: grid must be {HUES}x{SATS}x{VALUES}"
            );
        }
        f.looks
    })
}

pub(super) fn data(l: Lut) -> Option<&'static LookData> {
    let name = match l {
        Lut::None => return None,
        Lut::Natural => "Natural",
        Lut::Frontier => "Frontier",
        Lut::Crystal => "Crystal",
        Lut::Pakon => "Pakon",
    };
    looks().get(name)
}

/// Linear interpolation weights of `x` (clamped to 0..1) between `n` evenly
/// spaced nodes.
fn node_weights(x: f32, n: usize) -> [(usize, f32); 2] {
    let p = x.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (p as usize).min(n - 2);
    let t = p - i as f32;
    [(i, 1.0 - t), (i + 1, t)]
}

fn grey_curve(k: &[f32; 11], v: f32) -> f32 {
    let [(i, a), (j, b)] = node_weights(v, 11);
    k[i] * a + k[j] * b
}

/// A look as the GPU preview needs it: the hue / saturation / value map
/// flattened as `[hue][saturation][value]` (xyz = hue shift, saturation
/// scale, value shift) and the grey curves.
pub struct LookTables {
    pub grid: Vec<[f32; 4]>,
    pub grey: [[f32; 11]; 3],
}

/// Map size the GPU preview indexes with: hues, saturations, values.
pub const LOOK_GRID: [usize; 3] = [HUES, SATS, VALUES];

/// A prepared look (strength and saturation folded in).
#[derive(Clone, Copy)]
pub struct Look {
    data: Option<&'static LookData>,
    k: f32,
    saturation: f32,
    identity: bool,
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
        Self {
            data,
            k,
            saturation,
            identity,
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
            grid: d
                .grid
                .iter()
                .flatten()
                .flatten()
                .map(|g| [g[0], g[1], g[2], 0.0])
                .collect(),
            grey: d.grey,
        })
    }

    /// Apply to an encoded positive MelissaRGB pixel.
    #[inline]
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        if self.identity {
            return c;
        }
        let (h, s, v) = rgb_to_hsv([
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        ]);
        let sat = skin_kept(h, s, self.saturation);
        let Some(d) = self.data.filter(|_| self.k > 0.0) else {
            return hsv_to_rgb(h, (s * sat).min(1.0), v);
        };
        let k = self.k;
        // Hue / saturation / value map.
        let hp = h.rem_euclid(360.0) / 360.0 * HUES as f32;
        let hi = (hp as usize) % HUES;
        let ht = hp - hp.floor();
        let (mut dh, mut ds, mut dv) = (0.0f32, 0.0f32, 0.0f32);
        for (hn, hw) in [(hi, 1.0 - ht), ((hi + 1) % HUES, ht)] {
            for (sn, sw) in node_weights(s, SATS) {
                for (vn, vw) in node_weights(v, VALUES) {
                    let w = hw * sw * vw;
                    let g = d.grid[hn][sn][vn];
                    dh += w * g[0];
                    ds += w * g[1];
                    dv += w * g[2];
                }
            }
        }
        // Grey curves: their mean sets the tone, their spread the tint.
        let grey: [f32; 3] = std::array::from_fn(|c| grey_curve(&d.grey[c], v));
        let gv = (grey[0] + grey[1] + grey[2]) / 3.0;
        let v2 = v + (gv + dv - v) * k;
        let s2 = (s * (1.0 + (ds - 1.0) * k) * sat).clamp(0.0, 1.0);
        let mut o = hsv_to_rgb(h + dh * k, s2, v2.clamp(0.0, 1.0));
        for c in 0..3 {
            o[c] += (grey[c] - gv) * (1.0 - s) * k;
        }
        o
    }
}

/// The saturation scale `sat` for a colour of hue `h` (degrees) and
/// saturation `s`, eased back to 1 on skin tones, like the Frontier's
/// Bright Mode: primaries get more (or less) colour, faces keep theirs.
/// Skin: orange hues (about 5–45°) of low to middle saturation.
#[inline]
pub fn skin_kept(h: f32, s: f32, sat: f32) -> f32 {
    let dh = ((h - 25.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
    let hue = (1.0 - dh / 20.0).clamp(0.0, 1.0);
    let chroma = ((0.75 - s) / 0.25).clamp(0.0, 1.0);
    let skin = hue * hue * (3.0 - 2.0 * hue) * chroma;
    sat + (1.0 - sat) * skin
}

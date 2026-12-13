//! The measured look tables (`assets/looks.json`) and the [`Look`] prepared
//! from them for one settings state.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::super::color::{hsv_to_rgb, rgb_to_hsv, wrap_deg};
use super::super::settings::{Lut, Settings};

const HUES: usize = 24;
const SATS: usize = 5;
const VALUES: usize = 8;

pub(super) struct LookData {
    /// Largest amount (strength) the look supports.
    max_amount: f32,
    /// Encoded output of each channel for a grey of value 0, 0.1 … 1.
    grey: [[f32; 11]; 3],
    /// `[hue * SATS * VALUES + saturation * VALUES + value]` →
    /// [hue shift (degrees), saturation scale, value shift]. Flat so the
    /// per-pixel trilinear lookup walks one contiguous table.
    grid: Vec<[f32; 3]>,
    /// Chroma scale of saturation levels 1..=10 (level 5 = 1).
    saturation: [f32; 10],
}

/// The JSON shape of a look; [`LookData::grid`] is flattened on load.
#[derive(Deserialize)]
struct RawLookData {
    max_amount: f32,
    grey: [[f32; 11]; 3],
    /// `[hue][saturation][value]` → [hue shift, saturation scale, value shift].
    grid: Vec<Vec<Vec<[f32; 3]>>>,
    saturation: [f32; 10],
}

#[derive(Deserialize)]
struct LooksFile {
    looks: HashMap<String, RawLookData>,
}

/// Grid entry `[hue][saturation][value]` in the flat table.
#[inline(always)]
fn grid_at(hue: usize, sat: usize, value: usize) -> usize {
    (hue * SATS + sat) * VALUES + value
}

fn looks() -> &'static HashMap<String, LookData> {
    static L: OnceLock<HashMap<String, LookData>> = OnceLock::new();
    L.get_or_init(|| {
        let f: LooksFile = serde_json::from_str(include_str!("../../../assets/looks.json"))
            .expect("assets/looks.json");
        f.looks
            .into_iter()
            .map(|(name, l)| {
                assert!(
                    l.grid.len() == HUES
                        && l.grid
                            .iter()
                            .all(|h| h.len() == SATS && h.iter().all(|s| s.len() == VALUES)),
                    "look {name}: grid must be {HUES}x{SATS}x{VALUES}"
                );
                let grid = l.grid.iter().flatten().flatten().copied().collect();
                (
                    name,
                    LookData {
                        max_amount: l.max_amount,
                        grey: l.grey,
                        grid,
                        saturation: l.saturation,
                    },
                )
            })
            .collect()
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

/// The grey curve at `v`, by linear interpolation between its 11 nodes: the
/// per-channel form `Look::apply` inlines for the three channels, kept as
/// the reference it is tested against.
#[cfg(test)]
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
            grid: d.grid.iter().map(|g| [g[0], g[1], g[2], 0.0]).collect(),
            grey: d.grey,
        })
    }

    /// Apply to an encoded positive MelissaRGB pixel.
    #[inline(always)]
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        if self.identity {
            return c;
        }
        let (h, s, v) = rgb_to_hsv([
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        ]);
        // At saturation level 5 (the default) the skin easing is the
        // identity, so it is skipped.
        let sat = if self.saturation == 1.0 && h.is_finite() && s.is_finite() {
            1.0
        } else {
            skin_kept(h, s, self.saturation)
        };
        let Some(d) = self.data.filter(|_| self.k > 0.0) else {
            return hsv_to_rgb(h, (s * sat).min(1.0), v);
        };
        let k = self.k;
        // Hue / saturation / value map.
        let hp = wrap_deg(h) / 360.0 * HUES as f32;
        let hi = (hp as usize) % HUES;
        let ht = hp - hp.floor();
        // The two saturation and the two value nodes depend on the pixel but
        // not on the hue, so their weights are found once for the four
        // hue × saturation × value corners of each hue row.
        let sat_nodes = node_weights(s, SATS);
        let val_nodes = node_weights(v, VALUES);
        let (mut dh, mut ds, mut dv) = (0.0f32, 0.0f32, 0.0f32);
        for (hn, hw) in [(hi, 1.0 - ht), ((hi + 1) % HUES, ht)] {
            for (sn, sw) in sat_nodes {
                for (vn, vw) in val_nodes {
                    let w = hw * sw * vw;
                    let g = d.grid[grid_at(hn, sn, vn)];
                    dh += w * g[0];
                    ds += w * g[1];
                    dv += w * g[2];
                }
            }
        }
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
}

/// The saturation scale `sat` for a colour of hue `h` (degrees) and
/// saturation `s`, eased back to 1 on skin tones, like the Frontier's
/// Bright Mode: primaries get more (or less) colour, faces keep theirs.
/// Skin: orange hues (about 5–45°) of low to middle saturation.
#[inline]
pub fn skin_kept(h: f32, s: f32, sat: f32) -> f32 {
    let dh = (wrap_deg(h - 25.0 + 180.0) - 180.0).abs();
    let hue = (1.0 - dh / 20.0).clamp(0.0, 1.0);
    let chroma = ((0.75 - s) / 0.25).clamp(0.0, 1.0);
    let skin = hue * hue * (3.0 - 2.0 * hue) * chroma;
    sat + (1.0 - sat) * skin
}

/// Slice X4: the per-pixel look code as it was (a reference copy),
/// bit-identity against it over dense grids and random inputs, and an
/// ignored micro-benchmark of old against new.
#[cfg(test)]
mod x4_tests {
    use std::collections::HashMap;
    use std::sync::OnceLock;

    use super::*;
    use crate::engine::settings::Lut;

    /// The look as the JSON stores it (`[hue][saturation][value]`), with the
    /// per-pixel code of `Look::apply` before the weights were hoisted: the
    /// reference the restructured version must reproduce bit for bit.
    #[derive(Deserialize)]
    struct Raw {
        max_amount: f32,
        grey: [[f32; 11]; 3],
        grid: Vec<Vec<Vec<[f32; 3]>>>,
        saturation: [f32; 10],
    }

    #[derive(Deserialize)]
    struct RawFile {
        looks: HashMap<String, Raw>,
    }

    fn raw() -> &'static HashMap<String, Raw> {
        static R: OnceLock<HashMap<String, Raw>> = OnceLock::new();
        R.get_or_init(|| {
            serde_json::from_str::<RawFile>(include_str!("../../../assets/looks.json"))
                .expect("assets/looks.json")
                .looks
        })
    }

    fn name(l: Lut) -> &'static str {
        match l {
            Lut::None => "",
            Lut::Natural => "Natural",
            Lut::Frontier => "Frontier",
            Lut::Crystal => "Crystal",
            Lut::Pakon => "Pakon",
        }
    }

    /// `Look::apply` as it was (`k > 0` with a look selected).
    fn apply_reference(d: &Raw, k: f32, saturation: f32, c: [f32; 3]) -> [f32; 3] {
        let (h, s, v) = rgb_to_hsv([
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        ]);
        let sat = skin_kept(h, s, saturation);
        let hp = wrap_deg(h) / 360.0 * HUES as f32;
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

    /// The flat grid keeps the JSON's `[hue][saturation][value]` order,
    /// which the GPU preview indexes.
    #[test]
    fn flat_grid_matches_the_json() {
        for &l in Lut::ALL {
            if name(l).is_empty() {
                continue;
            }
            let d = &raw()[name(l)];
            let ld = &looks()[name(l)];
            let flat = &ld.grid;
            assert_eq!(flat.len(), HUES * SATS * VALUES);
            for hue in 0..HUES {
                for sat in 0..SATS {
                    for v in 0..VALUES {
                        assert_eq!(flat[grid_at(hue, sat, v)], d.grid[hue][sat][v]);
                    }
                }
            }
            assert_eq!(ld.grey, d.grey);
            assert_eq!(ld.max_amount, d.max_amount);
            assert_eq!(ld.saturation, d.saturation);
        }
    }

    fn pixels() -> Vec<[f32; 3]> {
        let mut v = Vec::new();
        for r in 0..=10 {
            for g in 0..=10 {
                for b in 0..=10 {
                    v.push([r as f32 / 10.0, g as f32 / 10.0, b as f32 / 10.0]);
                }
            }
        }
        // Just outside 0..1, and the values the curves' ends meet.
        for c in [
            [-1.0, 0.0, 0.0],
            [0.0, -1.0, 0.5],
            [1.5, 1.0, 0.5],
            [0.5, 2.0, 0.25],
            [0.999_999, 1.0, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.5, 0.5, 0.5],
            [0.75, 0.5, 0.25],
            [0.25, 0.5, 0.75],
            [f32::NAN, 0.5, 0.5],
            [0.5, f32::NAN, 0.5],
            [0.5, 0.5, f32::INFINITY],
        ] {
            v.push(c);
        }
        // A deterministic scatter over the cube.
        let mut state = 0x1234_5678u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        for _ in 0..2000 {
            v.push([next(), next(), next()]);
        }
        v
    }

    fn same(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|c| a[c].to_bits() == b[c].to_bits() || (a[c].is_nan() && b[c].is_nan()))
    }

    /// Every look, strength and saturation level: the hoisted weights, the
    /// skipped skin easing at level 5 and the flat grid leave every pixel's
    /// bits alone.
    #[test]
    fn apply_matches_reference() {
        let px = pixels();
        for &lut in Lut::ALL {
            if name(lut).is_empty() {
                continue;
            }
            let d = &raw()[name(lut)];
            for strength in [0.0, 40.0, 100.0] {
                for post_saturation in [1, 5, 8, 10] {
                    let s = Settings {
                        lut,
                        lut_strength: strength,
                        post_saturation,
                        ..Settings::default()
                    };
                    let l = Look::new(&s);
                    let (k, saturation, identity) = l.params();
                    for p in &px {
                        let got = l.apply(*p);
                        let want = if identity {
                            *p
                        } else if k > 0.0 {
                            apply_reference(d, k, saturation, *p)
                        } else {
                            // No look (or strength 0): only the saturation.
                            let (h, s0, v0) = rgb_to_hsv(p.map(|v| v.clamp(0.0, 1.0)));
                            hsv_to_rgb(h, (s0 * skin_kept(h, s0, saturation)).min(1.0), v0)
                        };
                        assert!(
                            same(got, want),
                            "{lut:?} {strength} {post_saturation}: {p:?}: {got:?} != {want:?}"
                        );
                    }
                }
            }
        }
    }

    /// `cargo test --release x4_bench_look -- --ignored --nocapture`.
    /// Old (recomputed weights) against new over 16 MP of encoded pixels;
    /// best of three passes, because other builds share the machine.
    #[test]
    #[ignore]
    fn x4_bench_look() {
        use std::hint::black_box;
        use std::time::Instant;

        const N: usize = 16_777_216;
        let mut state = 0x9e37_79b9u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        let px: Vec<[f32; 3]> = (0..N).map(|_| [next(), next(), next()]).collect();
        let s = Settings {
            lut: Lut::Frontier,
            lut_strength: 100.0,
            post_saturation: 5,
            ..Settings::default()
        };
        let l = Look::new(&s);
        let (k, saturation, _) = l.params();
        let d = &raw()["Frontier"];
        let mut old = 0.0f32;
        let mut new = 0.0f32;
        let mut dt_old = f64::INFINITY;
        let mut dt_new = f64::INFINITY;
        for _ in 0..3 {
            let t = Instant::now();
            for p in &px {
                old += apply_reference(d, k, saturation, *p)[1];
            }
            dt_old = dt_old.min(t.elapsed().as_secs_f64());
            let t = Instant::now();
            for p in &px {
                new += l.apply(*p)[1];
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

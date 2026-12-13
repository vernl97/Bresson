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
                let grid = l
                    .grid
                    .iter()
                    .flatten()
                    .flatten()
                    .map(|g| [g[0], g[1], g[2], 0.0])
                    .collect::<Vec<_>>();
                (
                    name,
                    LookData {
                        max_amount: l.max_amount,
                        grey: l.grey,
                        grid: grid.into_boxed_slice().try_into().expect("look grid"),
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
#[inline(always)]
fn node_weights(x: f32, n: usize) -> [(usize, f32); 2] {
    let p = x.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (p as usize).min(n - 2);
    let t = p - i as f32;
    [(i, 1.0 - t), (i + 1, t)]
}

/// The eight corner contributions of the hue / saturation / value map as
/// `[hue shift, saturation scale, value shift, 0]`, summed in the reference's
/// loop order (hue row, saturation node, value node): every lane is
/// bit-identical to `dh += w * g[0]` of the scalar walk. One four-wide
/// multiply and add per corner, never a fused one, so rounding matches.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn grid_sum(
    grid: &[[f32; 4]; GRID],
    b00: usize,
    b10: usize,
    ht: f32,
    sw: [f32; 2],
    vw: [f32; 2],
) -> [f32; 4] {
    use std::arch::aarch64::*;
    // SAFETY: register arithmetic on four lanes loaded from the fixed-size
    // grid; `base + row + col` stays below `GRID`, as in the scalar walk.
    unsafe {
        let mut sum = vdupq_n_f32(0.0);
        for (base, hw) in [(b00, 1.0 - ht), (b10, ht)] {
            for (row, sw) in [(0usize, sw[0]), (VALUES, sw[1])] {
                for (col, vw) in [(0usize, vw[0]), (1usize, vw[1])] {
                    let w = hw * sw * vw;
                    let g = vld1q_f32(grid[base + row + col].as_ptr());
                    sum = vaddq_f32(sum, vmulq_n_f32(g, w));
                }
            }
        }
        let mut out = [0.0f32; 4];
        vst1q_f32(out.as_mut_ptr(), sum);
        out
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
fn grid_sum(
    grid: &[[f32; 4]; GRID],
    b00: usize,
    b10: usize,
    ht: f32,
    sw: [f32; 2],
    vw: [f32; 2],
) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for (base, hw) in [(b00, 1.0 - ht), (b10, ht)] {
        for (row, sw) in [(0usize, sw[0]), (VALUES, sw[1])] {
            for (col, vw) in [(0usize, vw[0]), (1usize, vw[1])] {
                let w = hw * sw * vw;
                let g = grid[base + row + col];
                out[0] += w * g[0];
                out[1] += w * g[1];
                out[2] += w * g[2];
            }
        }
    }
    out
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
            grid: d.grid.to_vec(),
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

    /// Four pixels at a time, in structure-of-arrays form: the same look as
    /// [`Self::apply`] to rounding (well under 1e-5), shaped so its result
    /// feeds the 4-wide output stage without a trip through memory.
    ///
    /// The hue / saturation / value maths runs branchlessly in four lanes;
    /// the eight grid corners are still gathered per pixel, but the four
    /// pixels' gathers are independent and overlap in the out-of-order core.
    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(crate) unsafe fn apply4_soa(
        &self,
        r: float32x4_t,
        g: float32x4_t,
        b: float32x4_t,
    ) -> (float32x4_t, float32x4_t, float32x4_t) {
        match self.mode {
            Mode::Identity => (r, g, b),
            Mode::Sat => sat4(r, g, b, self.saturation, self.unit_sat),
            Mode::Full { data, k } => full4(r, g, b, data, k, self.saturation, self.unit_sat),
        }
    }
}

// ---- Four-wide look (aarch64 NEON) -----------------------------------------

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;

/// `v + a` for a scalar `a`: there is no `vaddq_n_f32` intrinsic.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn add_n(v: float32x4_t, a: f32) -> float32x4_t {
    vaddq_f32(v, vdupq_n_f32(a))
}

/// `v - a` for a scalar `a`: there is no `vsubq_n_f32` intrinsic.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn sub_n(v: float32x4_t, a: f32) -> float32x4_t {
    vsubq_f32(v, vdupq_n_f32(a))
}

/// The scalar [`node_weights`] for four lanes: the 4-wide `p` in 0..=n-1
/// already, returns the node index, the two weights and the fraction.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn node4(x: float32x4_t, n: usize) -> (int32x4_t, float32x4_t, float32x4_t) {
    let p = vmulq_n_f32(
        vminq_f32(vmaxq_f32(x, vdupq_n_f32(0.0)), vdupq_n_f32(1.0)),
        (n - 1) as f32,
    );
    let f = vrndmq_f32(p);
    // The node index stops one short of the top, as in `node_weights`, and
    // the fraction is measured from that clamped index.
    let i = vminq_f32(f, vdupq_n_f32((n - 2) as f32));
    let t = vsubq_f32(p, i);
    (vcvtmq_s32_f32(i), vsubq_f32(vdupq_n_f32(1.0), t), t)
}

/// [`wrap_deg`] in four lanes: `h - 360 * floor(h / 360)`. Exact for the
/// look's ranges, where it is the scalar function's own conditional add or
/// subtract; away from them it is the same remainder to rounding.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn wrap4(h: float32x4_t) -> float32x4_t {
    let turns = vrndmq_f32(vmulq_n_f32(h, 1.0 / 360.0));
    vfmsq_f32(h, turns, vdupq_n_f32(360.0))
}

/// [`rgb_to_hsv`] in four lanes: the three sector candidates are all
/// computed and selected, so no pixel takes a branch.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn rgb_to_hsv4(
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    let zero = vdupq_n_f32(0.0);
    let mx = vmaxq_f32(vmaxq_f32(r, g), b);
    let mn = vminq_f32(vminq_f32(r, g), b);
    let d = vsubq_f32(mx, mn);
    let s = vbslq_f32(vcgtq_f32(mx, zero), vdivq_f32(d, mx), zero);
    let x = vdivq_f32(vsubq_f32(g, b), d);
    let hr = vmulq_n_f32(vbslq_f32(vcltq_f32(x, zero), add_n(x, 6.0), x), 60.0);
    let hg = vmulq_n_f32(add_n(vdivq_f32(vsubq_f32(b, r), d), 2.0), 60.0);
    let hb = vmulq_n_f32(add_n(vdivq_f32(vsubq_f32(r, g), d), 4.0), 60.0);
    // Ties resolve like the scalar `else if`: red, then green, then blue.
    let mr = vceqq_f32(mx, r);
    let mg = vandq_u32(vmvnq_u32(mr), vceqq_f32(mx, g));
    let h = vbslq_f32(mr, hr, vbslq_f32(mg, hg, hb));
    let h = vbslq_f32(vcleq_f32(d, vdupq_n_f32(1e-9)), zero, h);
    (h, s, mx)
}

/// [`hsv_to_rgb`] in four lanes: all six sectors are combined with masks,
/// so a scan of many hues never mispredicts.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn hsv_to_rgb4(
    h: float32x4_t,
    s: float32x4_t,
    v: float32x4_t,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    let zero = vdupq_n_f32(0.0);
    let one = vdupq_n_f32(1.0);
    let h6 = vdivq_f32(wrap4(h), vdupq_n_f32(60.0));
    let i_f = vrndmq_f32(h6);
    let f = vsubq_f32(h6, i_f);
    let p = vmulq_f32(v, vsubq_f32(one, s));
    let q = vmulq_f32(v, vsubq_f32(one, vmulq_f32(s, f)));
    let t = vmulq_f32(v, vsubq_f32(one, vmulq_f32(s, vsubq_f32(one, f))));
    let i = vcvtmq_s32_f32(i_f);
    let at = |k: i32| vceqq_s32(i, vdupq_n_s32(k));
    let mut or = v;
    let mut og = p;
    let mut ob = q;
    let m = at(0);
    (or, og, ob) = (
        vbslq_f32(m, v, or),
        vbslq_f32(m, t, og),
        vbslq_f32(m, p, ob),
    );
    let m = at(1);
    (or, og, ob) = (
        vbslq_f32(m, q, or),
        vbslq_f32(m, v, og),
        vbslq_f32(m, p, ob),
    );
    let m = at(2);
    (or, og, ob) = (
        vbslq_f32(m, p, or),
        vbslq_f32(m, v, og),
        vbslq_f32(m, t, ob),
    );
    let m = at(3);
    (or, og, ob) = (
        vbslq_f32(m, p, or),
        vbslq_f32(m, q, og),
        vbslq_f32(m, v, ob),
    );
    let m = at(4);
    (or, og, ob) = (
        vbslq_f32(m, t, or),
        vbslq_f32(m, p, og),
        vbslq_f32(m, v, ob),
    );
    let grey = vcleq_f32(s, zero);
    (
        vbslq_f32(grey, v, or),
        vbslq_f32(grey, v, og),
        vbslq_f32(grey, v, ob),
    )
}

/// [`skin_kept`] in four lanes.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn skin_kept4(h: float32x4_t, s: float32x4_t, sat: f32) -> float32x4_t {
    let one = vdupq_n_f32(1.0);
    let dh = vabsq_f32(sub_n(wrap4(add_n(sub_n(h, 25.0), 180.0)), 180.0));
    let hue = vminq_f32(
        vmaxq_f32(
            vsubq_f32(one, vdivq_f32(dh, vdupq_n_f32(20.0))),
            vdupq_n_f32(0.0),
        ),
        one,
    );
    let chroma = vminq_f32(
        vmaxq_f32(
            vdivq_f32(vsubq_f32(vdupq_n_f32(0.75), s), vdupq_n_f32(0.25)),
            vdupq_n_f32(0.0),
        ),
        one,
    );
    let skin = vmulq_f32(
        vmulq_f32(hue, hue),
        vmulq_f32(vsubq_f32(vdupq_n_f32(3.0), vaddq_f32(hue, hue)), chroma),
    );
    vaddq_f32(
        vdupq_n_f32(sat),
        vmulq_f32(vsubq_f32(one, vdupq_n_f32(sat)), skin),
    )
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn sat_scale4(
    h: float32x4_t,
    s: float32x4_t,
    saturation: f32,
    unit_sat: bool,
) -> float32x4_t {
    if !unit_sat {
        return skin_kept4(h, s, saturation);
    }
    // The scalar skip is only valid for finite hues and saturations; on the
    // common all-finite quad the easing is the identity outright.
    let inf = vdupq_n_f32(f32::INFINITY);
    let finite = vandq_u32(vcltq_f32(vabsq_f32(h), inf), vcltq_f32(vabsq_f32(s), inf));
    if vmaxvq_u32(vmvnq_u32(finite)) == 0 {
        return vdupq_n_f32(1.0);
    }
    vbslq_f32(finite, vdupq_n_f32(1.0), skin_kept4(h, s, saturation))
}

/// [`Look::saturation_only`] in four lanes.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn sat4(
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
    saturation: f32,
    unit_sat: bool,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    let (r, g, b) = (
        vminq_f32(vmaxq_f32(r, vdupq_n_f32(0.0)), vdupq_n_f32(1.0)),
        vminq_f32(vmaxq_f32(g, vdupq_n_f32(0.0)), vdupq_n_f32(1.0)),
        vminq_f32(vmaxq_f32(b, vdupq_n_f32(0.0)), vdupq_n_f32(1.0)),
    );
    let (h, s, v) = rgb_to_hsv4(r, g, b);
    let sat = sat_scale4(h, s, saturation, unit_sat);
    hsv_to_rgb4(h, vminq_f32(vmulq_f32(s, sat), vdupq_n_f32(1.0)), v)
}

/// [`Look::full`] in four lanes.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn full4(
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
    d: &LookData,
    k: f32,
    saturation: f32,
    unit_sat: bool,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    let zero = vdupq_n_f32(0.0);
    let one = vdupq_n_f32(1.0);
    let clamp01 = |v: float32x4_t| vminq_f32(vmaxq_f32(v, zero), one);
    let (r, g, b) = (clamp01(r), clamp01(g), clamp01(b));
    let (h, s, v) = rgb_to_hsv4(r, g, b);
    let sat = sat_scale4(h, s, saturation, unit_sat);

    // Hue node and fraction, exactly as `full` computes them.
    let hp = vmulq_n_f32(vdivq_f32(wrap4(h), vdupq_n_f32(360.0)), HUES as f32);
    let hi_f = vrndmq_f32(hp);
    let ht = vsubq_f32(hp, hi_f);
    let hi = vcvtmq_s32_f32(hi_f);
    // Saturation and value nodes, from the same inputs as the scalar walk.
    let (s0, sw0, sw1) = node4(s, SATS);
    let (v0, vw0, vw1) = node4(v, VALUES);
    let (gi, ga, gb) = node4(v, 11);

    let mut hi_a = [0i32; 4];
    let mut ht_a = [0.0f32; 4];
    let mut s0_a = [0i32; 4];
    let mut v0_a = [0i32; 4];
    let mut sw0_a = [0.0f32; 4];
    let mut sw1_a = [0.0f32; 4];
    let mut vw0_a = [0.0f32; 4];
    let mut vw1_a = [0.0f32; 4];
    let mut gi_a = [0i32; 4];
    let mut ga_a = [0.0f32; 4];
    let mut gb_a = [0.0f32; 4];
    // SAFETY: contiguous four-lane stores into local arrays.
    unsafe {
        vst1q_s32(hi_a.as_mut_ptr(), hi);
        vst1q_f32(ht_a.as_mut_ptr(), ht);
        vst1q_s32(s0_a.as_mut_ptr(), s0);
        vst1q_s32(v0_a.as_mut_ptr(), v0);
        vst1q_f32(sw0_a.as_mut_ptr(), sw0);
        vst1q_f32(sw1_a.as_mut_ptr(), sw1);
        vst1q_f32(vw0_a.as_mut_ptr(), vw0);
        vst1q_f32(vw1_a.as_mut_ptr(), vw1);
        vst1q_s32(gi_a.as_mut_ptr(), gi);
        vst1q_f32(ga_a.as_mut_ptr(), ga);
        vst1q_f32(gb_a.as_mut_ptr(), gb);
    }

    // Eight corner loads per pixel, the four pixels' walks interleaved.
    let mut dh_a = [0.0f32; 4];
    let mut ds_a = [0.0f32; 4];
    let mut dv_a = [0.0f32; 4];
    let mut grey = [[0.0f32; 4]; 3];
    for lane in 0..4 {
        let h0 = (hi_a[lane] as usize) % HUES;
        let h1 = (h0 + 1) % HUES;
        let b00 = grid_at(h0, s0_a[lane] as usize, v0_a[lane] as usize);
        let b10 = grid_at(h1, s0_a[lane] as usize, v0_a[lane] as usize);
        let [dh, ds, dv, _] = grid_sum(
            &d.grid,
            b00,
            b10,
            ht_a[lane],
            [sw0_a[lane], sw1_a[lane]],
            [vw0_a[lane], vw1_a[lane]],
        );
        dh_a[lane] = dh;
        ds_a[lane] = ds;
        dv_a[lane] = dv;
        let (i, j) = (gi_a[lane] as usize, (gi_a[lane] + 1) as usize);
        for c in 0..3 {
            grey[c][lane] = d.grey[c][i] * ga_a[lane] + d.grey[c][j] * gb_a[lane];
        }
    }

    // SAFETY: contiguous four-lane loads from local arrays.
    let (dh, ds, dv, gr, gg, gb2) = unsafe {
        (
            vld1q_f32(dh_a.as_ptr()),
            vld1q_f32(ds_a.as_ptr()),
            vld1q_f32(dv_a.as_ptr()),
            vld1q_f32(grey[0].as_ptr()),
            vld1q_f32(grey[1].as_ptr()),
            vld1q_f32(grey[2].as_ptr()),
        )
    };
    let gv = vdivq_f32(vaddq_f32(vaddq_f32(gr, gg), gb2), vdupq_n_f32(3.0));
    let v2 = clamp01(vaddq_f32(
        v,
        vmulq_n_f32(vsubq_f32(vaddq_f32(gv, dv), v), k),
    ));
    let s2 = clamp01(vmulq_f32(
        vmulq_f32(s, vaddq_f32(one, vmulq_n_f32(vsubq_f32(ds, one), k))),
        sat,
    ));
    let (or, og, ob) = hsv_to_rgb4(vaddq_f32(h, vmulq_n_f32(dh, k)), s2, v2);
    let spread =
        |grey_c: float32x4_t| vmulq_n_f32(vmulq_f32(vsubq_f32(grey_c, gv), vsubq_f32(one, s)), k);
    (
        vaddq_f32(or, spread(gr)),
        vaddq_f32(og, spread(gg)),
        vaddq_f32(ob, spread(gb2)),
    )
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
                        assert_eq!(&flat[grid_at(hue, sat, v)][..3], &d.grid[hue][sat][v][..]);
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

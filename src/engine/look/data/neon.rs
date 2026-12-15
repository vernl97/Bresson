//! Four-wide look evaluation on aarch64 NEON: the lane helpers, the
//! RGB ↔ HSV conversions and skin easing in four lanes, the
//! saturation-only path, and the [`Look::apply4_soa`] dispatch. The full
//! path is in `neon_full`.

use std::arch::aarch64::*;

use super::neon_full::full4;
use super::{Look, Mode};

impl Look {
    /// Four pixels at a time, in structure-of-arrays form: the same look as
    /// [`Self::apply`] to rounding (well under 1e-5), shaped so its result
    /// feeds the 4-wide output stage without a trip through memory.
    ///
    /// The hue / saturation / value maths runs branchlessly in four lanes;
    /// the eight grid corners are still gathered per pixel, but the four
    /// pixels' gathers are independent and overlap in the out-of-order core.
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

/// `v + a` for a scalar `a`: there is no `vaddq_n_f32` intrinsic.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn add_n(v: float32x4_t, a: f32) -> float32x4_t {
    vaddq_f32(v, vdupq_n_f32(a))
}

/// `v - a` for a scalar `a`: there is no `vsubq_n_f32` intrinsic.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn sub_n(v: float32x4_t, a: f32) -> float32x4_t {
    vsubq_f32(v, vdupq_n_f32(a))
}

/// The scalar `node_weights` for four lanes: the 4-wide `p` in 0..=n-1
/// already, returns the node index, the two weights and the fraction.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn node4(x: float32x4_t, n: usize) -> (int32x4_t, float32x4_t, float32x4_t) {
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

/// `wrap_deg` in four lanes: `h - 360 * floor(h / 360)`. Exact for the
/// look's ranges, where it is the scalar function's own conditional add or
/// subtract; away from them it is the same remainder to rounding.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn wrap4(h: float32x4_t) -> float32x4_t {
    let turns = vrndmq_f32(vmulq_n_f32(h, 1.0 / 360.0));
    vfmsq_f32(h, turns, vdupq_n_f32(360.0))
}

/// `rgb_to_hsv` in four lanes: the sector numerator is selected first, so
/// each quad does two divisions (saturation and one hue sector) instead of
/// four, and no pixel takes a branch.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn rgb_to_hsv4(
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    let zero = vdupq_n_f32(0.0);
    let one = vdupq_n_f32(1.0);
    let mx = vmaxq_f32(vmaxq_f32(r, g), b);
    let mn = vminq_f32(vminq_f32(r, g), b);
    let d = vsubq_f32(mx, mn);
    let s = vbslq_f32(vcgtq_f32(mx, zero), vdivq_f32(d, mx), zero);
    // Where the range is (near) zero the hue is masked to zero below; divide
    // by 1 there so the division never sees zero. The compare is false for
    // NaN, which keeps a NaN range propagating as before.
    let d_safe = vbslq_f32(vcleq_f32(d, vdupq_n_f32(1e-9)), one, d);
    // Ties resolve like the scalar `else if`: red, then green, then blue.
    let mr = vceqq_f32(mx, r);
    let mg = vandq_u32(vmvnq_u32(mr), vceqq_f32(mx, g));
    let n = vbslq_f32(
        mr,
        vsubq_f32(g, b),
        vbslq_f32(mg, vsubq_f32(b, r), vsubq_f32(r, g)),
    );
    let x = vdivq_f32(n, d_safe);
    let hr_off = vbslq_f32(vcltq_f32(x, zero), vdupq_n_f32(6.0), zero);
    let off = vbslq_f32(
        mr,
        hr_off,
        vbslq_f32(mg, vdupq_n_f32(2.0), vdupq_n_f32(4.0)),
    );
    let h = vmulq_n_f32(vaddq_f32(x, off), 60.0);
    let h = vbslq_f32(vcleq_f32(d, vdupq_n_f32(1e-9)), zero, h);
    (h, s, mx)
}

/// `hsv_to_rgb` in four lanes: all six sectors are combined with masks,
/// so a scan of many hues never mispredicts.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn hsv_to_rgb4(
    h: float32x4_t,
    s: float32x4_t,
    v: float32x4_t,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    let zero = vdupq_n_f32(0.0);
    let one = vdupq_n_f32(1.0);
    let h6 = vmulq_n_f32(wrap4(h), 1.0 / 60.0);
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

/// `skin_kept` in four lanes.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn skin_kept4(h: float32x4_t, s: float32x4_t, sat: f32) -> float32x4_t {
    let one = vdupq_n_f32(1.0);
    let dh = vabsq_f32(sub_n(wrap4(add_n(sub_n(h, 25.0), 180.0)), 180.0));
    let hue = vminq_f32(
        vmaxq_f32(vsubq_f32(one, vmulq_n_f32(dh, 0.05)), vdupq_n_f32(0.0)),
        one,
    );
    let chroma = vminq_f32(
        vmaxq_f32(
            vmulq_n_f32(vsubq_f32(vdupq_n_f32(0.75), s), 4.0),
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

#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn sat_scale4(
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

/// `Look::saturation_only` in four lanes.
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

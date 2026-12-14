//! The full four-wide look on aarch64 NEON: `Look::full` in four lanes,
//! gathering each pixel's eight grid corners and applying the grey curves.

use std::arch::aarch64::*;

use super::grid::{grid_at, grid_sum_v};
use super::neon::{hsv_to_rgb4, node4, rgb_to_hsv4, sat_scale4, wrap4};
use super::{HUES, LookData, SATS, VALUES};

/// `Look::full` in four lanes.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn full4(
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
    let hp = vmulq_n_f32(vmulq_n_f32(wrap4(h), 1.0 / 360.0), HUES as f32);
    let hi_f = vrndmq_f32(hp);
    let ht = vsubq_f32(hp, hi_f);
    let hi = vcvtmq_s32_f32(hi_f);
    // Saturation and value nodes, from the same inputs as the scalar walk.
    let (s0, sw0, sw1) = node4(s, SATS);
    let (v0, vw0, vw1) = node4(v, VALUES);
    let (gi, ga, gb) = node4(v, 11);

    // Grey endpoints per lane, inserted straight into four-lane registers.
    let mut grey_a = [zero; 3];
    let mut grey_b = [zero; 3];
    // Each lane's eight grid corners stay in one register; the four results
    // are transposed into channel vectors below without touching memory.
    macro_rules! lane {
        ($l:literal) => {{
            let hi_l = vgetq_lane_s32::<$l>(hi);
            let s0_l = vgetq_lane_s32::<$l>(s0);
            let v0_l = vgetq_lane_s32::<$l>(v0);
            let ht_l = vgetq_lane_f32::<$l>(ht);
            let sw_l = [vgetq_lane_f32::<$l>(sw0), vgetq_lane_f32::<$l>(sw1)];
            let vw_l = [vgetq_lane_f32::<$l>(vw0), vgetq_lane_f32::<$l>(vw1)];
            let h0 = (hi_l as usize) % HUES;
            let h1 = if h0 + 1 == HUES { 0 } else { h0 + 1 };
            let b00 = grid_at(h0, s0_l as usize, v0_l as usize);
            let b10 = grid_at(h1, s0_l as usize, v0_l as usize);
            let sum = grid_sum_v(&d.grid, b00, b10, ht_l, sw_l, vw_l);
            let gi_l = vgetq_lane_s32::<$l>(gi) as usize;
            for c in 0..3 {
                grey_a[c] = vsetq_lane_f32::<$l>(d.grey[c][gi_l], grey_a[c]);
                grey_b[c] = vsetq_lane_f32::<$l>(d.grey[c][gi_l + 1], grey_b[c]);
            }
            sum
        }};
    }
    let sum0 = lane!(0);
    let sum1 = lane!(1);
    let sum2 = lane!(2);
    let sum3 = lane!(3);
    // 4x4 transpose of the per-lane [dh, ds, dv, 0] rows.
    let a0 = vtrn1q_f32(sum0, sum1);
    let a1 = vtrn2q_f32(sum0, sum1);
    let b0 = vtrn1q_f32(sum2, sum3);
    let b1 = vtrn2q_f32(sum2, sum3);
    let dh = vcombine_f32(vget_low_f32(a0), vget_low_f32(b0));
    let ds = vcombine_f32(vget_low_f32(a1), vget_low_f32(b1));
    let dv = vcombine_f32(vget_high_f32(a0), vget_high_f32(b0));
    let gr = vaddq_f32(vmulq_f32(grey_a[0], ga), vmulq_f32(grey_b[0], gb));
    let gg = vaddq_f32(vmulq_f32(grey_a[1], ga), vmulq_f32(grey_b[1], gb));
    let gb2 = vaddq_f32(vmulq_f32(grey_a[2], ga), vmulq_f32(grey_b[2], gb));
    let gv = vmulq_n_f32(vaddq_f32(vaddq_f32(gr, gg), gb2), 1.0 / 3.0);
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

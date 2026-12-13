//! The full four-wide look on aarch64 NEON: `Look::full` in four lanes,
//! gathering each pixel's eight grid corners and applying the grey curves.

use std::arch::aarch64::*;

use super::grid::{grid_at, grid_sum};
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

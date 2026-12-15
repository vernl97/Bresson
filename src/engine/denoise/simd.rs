//! NEON horizontal row passes for the guided filter's channel counts.
//!
//! Every lane repeats the scalar per-channel operation and its order, so the
//! output bits match the scalar passes exactly.

use super::box_blur::{BoxBlur, at};

/// NEON across the four channels of `N = 4` rows: one vector holds a pixel,
/// so each lane follows the scalar running-sum order exactly.
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn row_pass4_neon(src: *const f32, out: *mut f32, w: usize, b: BoxBlur) {
    use std::arch::aarch64::*;
    if w == 0 {
        return;
    }
    let ri = b.inner as isize;
    let ro = b.outer as isize;
    let load = |x: usize| vld1q_f32(src.add(x * 4));
    let mut acc = vdupq_n_f32(0.0);
    for k in -ri..=ri {
        acc = vaddq_f32(acc, load(at(k, w)));
    }
    let frac = vdupq_n_f32(b.frac);
    let norm = vdupq_n_f32(b.norm);
    let div = |a: float32x4_t| vdivq_f32(a, norm);
    let left_end = b.outer.min(w);
    let right_start = w.saturating_sub(b.outer).max(left_end);
    for x in 0..left_end {
        let xi = x as isize;
        let (lo, hi) = (load(at(xi - ro, w)), load(at(xi + ro, w)));
        let o = div(vaddq_f32(acc, vmulq_f32(frac, vaddq_f32(lo, hi))));
        vst1q_f32(out.add(x * 4), o);
        let sub = load(at(xi - ri, w));
        acc = vaddq_f32(acc, vsubq_f32(hi, sub));
    }
    if left_end < right_start {
        for x in left_end..right_start {
            let lo = load(x - b.outer);
            let hi = load(x + b.outer);
            let sub = load(x - b.inner);
            let o = div(vaddq_f32(acc, vmulq_f32(frac, vaddq_f32(lo, hi))));
            vst1q_f32(out.add(x * 4), o);
            acc = vaddq_f32(acc, vsubq_f32(hi, sub));
        }
    }
    for x in right_start..w {
        let xi = x as isize;
        let (lo, hi) = (load(at(xi - ro, w)), load(at(xi + ro, w)));
        let o = div(vaddq_f32(acc, vmulq_f32(frac, vaddq_f32(lo, hi))));
        vst1q_f32(out.add(x * 4), o);
        let sub = load(at(xi - ri, w));
        acc = vaddq_f32(acc, vsubq_f32(hi, sub));
    }
}

/// NEON across the two channels of `N = 2` rows.
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn row_pass2_neon(src: *const f32, out: *mut f32, w: usize, b: BoxBlur) {
    use std::arch::aarch64::*;
    if w == 0 {
        return;
    }
    let ri = b.inner as isize;
    let ro = b.outer as isize;
    let load = |x: usize| vld1_f32(src.add(x * 2));
    let mut acc = vdup_n_f32(0.0);
    for k in -ri..=ri {
        acc = vadd_f32(acc, load(at(k, w)));
    }
    let norm = vdup_n_f32(b.norm);
    let frac = b.frac;
    let left_end = b.outer.min(w);
    let right_start = w.saturating_sub(b.outer).max(left_end);
    for x in 0..left_end {
        let xi = x as isize;
        let (lo, hi) = (load(at(xi - ro, w)), load(at(xi + ro, w)));
        let o = vdiv_f32(vadd_f32(acc, vmul_n_f32(vadd_f32(lo, hi), frac)), norm);
        vst1_f32(out.add(x * 2), o);
        let sub = load(at(xi - ri, w));
        acc = vadd_f32(acc, vsub_f32(hi, sub));
    }
    if left_end < right_start {
        for x in left_end..right_start {
            let lo = load(x - b.outer);
            let hi = load(x + b.outer);
            let sub = load(x - b.inner);
            let o = vdiv_f32(vadd_f32(acc, vmul_n_f32(vadd_f32(lo, hi), frac)), norm);
            vst1_f32(out.add(x * 2), o);
            acc = vadd_f32(acc, vsub_f32(hi, sub));
        }
    }
    for x in right_start..w {
        let xi = x as isize;
        let (lo, hi) = (load(at(xi - ro, w)), load(at(xi + ro, w)));
        let o = vdiv_f32(vadd_f32(acc, vmul_n_f32(vadd_f32(lo, hi), frac)), norm);
        vst1_f32(out.add(x * 2), o);
        let sub = load(at(xi - ri, w));
        acc = vadd_f32(acc, vsub_f32(hi, sub));
    }
}

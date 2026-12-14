//! Trilinear interpolation over a look's hue / saturation / value grid:
//! node weights, the flat grid offset, and the eight-corner sum whose
//! accumulation order reproduces the reference walk bit for bit.

use super::{GRID, SATS, VALUES};

/// Grid entry `[hue][saturation][value]` in the flat table.
#[inline(always)]
pub(super) fn grid_at(hue: usize, sat: usize, value: usize) -> usize {
    (hue * SATS + sat) * VALUES + value
}

/// Linear interpolation weights of `x` (clamped to 0..1) between `n` evenly
/// spaced nodes.
#[inline(always)]
pub(super) fn node_weights(x: f32, n: usize) -> [(usize, f32); 2] {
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
pub(super) fn grid_sum_v(
    grid: &[[f32; 4]; GRID],
    b00: usize,
    b10: usize,
    ht: f32,
    sw: [f32; 2],
    vw: [f32; 2],
) -> std::arch::aarch64::float32x4_t {
    use std::arch::aarch64::*;
    // SAFETY: register arithmetic on four lanes loaded from the fixed-size
    // grid; `base + row + col` stays below `GRID`, as in the scalar walk.
    unsafe {
        let mut sum = vdupq_n_f32(0.0);
        for (base, hw) in [(b00, 1.0 - ht), (b10, ht)] {
            let [s0, s1] = [base, base + VALUES];
            let [w00, w01] = [hw * sw[0], hw * sw[1]];
            for (row, ws) in [(s0, w00), (s1, w01)] {
                let g0 = vld1q_f32(grid[row].as_ptr());
                sum = vaddq_f32(sum, vmulq_n_f32(g0, ws * vw[0]));
                let g1 = vld1q_f32(grid[row + 1].as_ptr());
                sum = vaddq_f32(sum, vmulq_n_f32(g1, ws * vw[1]));
            }
        }
        sum
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(super) fn grid_sum(
    grid: &[[f32; 4]; GRID],
    b00: usize,
    b10: usize,
    ht: f32,
    sw: [f32; 2],
    vw: [f32; 2],
) -> [f32; 4] {
    use std::arch::aarch64::*;
    let sum = grid_sum_v(grid, b00, b10, ht, sw, vw);
    let mut out = [0.0f32; 4];
    // SAFETY: contiguous four-lane store into a local array.
    unsafe { vst1q_f32(out.as_mut_ptr(), sum) };
    out
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub(super) fn grid_sum(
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
pub(super) fn grey_curve(k: &[f32; 11], v: f32) -> f32 {
    let [(i, a), (j, b)] = node_weights(v, 11);
    k[i] * a + k[j] * b
}

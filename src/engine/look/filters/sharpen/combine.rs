//! The final sharpen combine over covariance, fine and wide bands.

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::float32x4_t;

use crate::engine::color::luma;

use super::GRAIN_DAMP;

/// Row slices and parameters of the final sharpen combine.
pub(super) struct Combine<'a> {
    pub(super) cov: [&'a [f32]; 6],
    pub(super) fine: [&'a [f32]; 3],
    pub(super) wide: [&'a [f32]; 3],
    pub(super) amount: f32,
    pub(super) threshold: f32,
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn corr4(xy: float32x4_t, xx: float32x4_t, yy: float32x4_t) -> float32x4_t {
    use std::arch::aarch64::*;
    // SAFETY: aarch64 NEON; separate mul/sqrt/max/div keep scalar order.
    unsafe {
        vdivq_f32(
            xy,
            vmaxq_f32(vsqrtq_f32(vmulq_f32(xx, yy)), vdupq_n_f32(1e-12)),
        )
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn clamp01_4(v: float32x4_t) -> float32x4_t {
    use std::arch::aarch64::*;
    // SAFETY: aarch64 NEON. Selects match `f32::clamp` for both signed zeros
    // and NaNs as well.
    unsafe {
        let zero = vdupq_n_f32(0.0);
        let one = vdupq_n_f32(1.0);
        let v = vbslq_f32(vcgtq_f32(zero, v), zero, v);
        vbslq_f32(vcgtq_f32(v, one), one, v)
    }
}

impl Combine<'_> {
    pub(super) fn row(&self, row: &mut [[f32; 3]]) {
        #[cfg(target_arch = "aarch64")]
        self.neon_row(row);
        #[cfg(not(target_arch = "aarch64"))]
        self.scalar_row(row, 0, row.len());
    }

    fn scalar_row(&self, row: &mut [[f32; 3]], from: usize, to: usize) {
        let corr = |xy: f32, xx: f32, yy: f32| xy / (xx * yy).sqrt().max(1e-12);
        for x in from..to {
            let r = (corr(self.cov[3][x], self.cov[0][x], self.cov[1][x])
                + corr(self.cov[4][x], self.cov[1][x], self.cov[2][x])
                + corr(self.cov[5][x], self.cov[0][x], self.cov[2][x]))
                / 3.0;
            // 0 for grain (uncorrelated) … 1 for an edge.
            let t = ((r - 0.3) / 0.5).clamp(0.0, 1.0);
            let edge = t * t * (3.0 - 2.0 * t);
            let f = [self.fine[0][x], self.fine[1][x], self.fine[2][x]];
            let mid = [
                self.wide[0][x] - f[0],
                self.wide[1][x] - f[1],
                self.wide[2][x] - f[2],
            ];
            let mut d = luma(f);
            if self.threshold > 0.0 && d.abs() < self.threshold {
                d *= d.abs() / self.threshold;
            }
            let a = self.amount * edge * d;
            for c in 0..3 {
                row[x][c] = (row[x][c] + a - GRAIN_DAMP * (1.0 - edge) * mid[c]).clamp(0.0, 1.0);
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    fn neon_row(&self, row: &mut [[f32; 3]]) {
        use std::arch::aarch64::*;
        let n = row.len();
        let mut x = 0;
        let th_on = self.threshold > 0.0;
        let p = row.as_mut_ptr();
        // SAFETY: each iteration touches x..x+4 inside `row`, and every other
        // slice is a whole row of the same length; intrinsics keep the scalar
        // operation order (no fused multiply-adds).
        unsafe {
            let thv = vdupq_n_f32(self.threshold);
            let one = vdupq_n_f32(1.0);
            let (two, three, half) = (vdupq_n_f32(2.0), vdupq_n_f32(3.0), vdupq_n_f32(0.5));
            let c03 = vdupq_n_f32(0.3);
            while x + 4 <= n {
                let ld = |s: &[f32]| s.as_ptr().add(x);
                let (c0, c1, c2) = (
                    vld1q_f32(ld(self.cov[0])),
                    vld1q_f32(ld(self.cov[1])),
                    vld1q_f32(ld(self.cov[2])),
                );
                let (c3, c4, c5) = (
                    vld1q_f32(ld(self.cov[3])),
                    vld1q_f32(ld(self.cov[4])),
                    vld1q_f32(ld(self.cov[5])),
                );
                let (f0, f1, f2) = (
                    vld1q_f32(ld(self.fine[0])),
                    vld1q_f32(ld(self.fine[1])),
                    vld1q_f32(ld(self.fine[2])),
                );
                let (w0, w1, w2) = (
                    vld1q_f32(ld(self.wide[0])),
                    vld1q_f32(ld(self.wide[1])),
                    vld1q_f32(ld(self.wide[2])),
                );
                let r = vdivq_f32(
                    vaddq_f32(
                        vaddq_f32(corr4(c3, c0, c1), corr4(c4, c1, c2)),
                        corr4(c5, c0, c2),
                    ),
                    three,
                );
                let t = clamp01_4(vdivq_f32(vsubq_f32(r, c03), half));
                let edge = vmulq_f32(vmulq_f32(t, t), vsubq_f32(three, vmulq_f32(two, t)));
                let mut d = vaddq_f32(
                    vaddq_f32(vmulq_n_f32(f0, 0.2126), vmulq_n_f32(f1, 0.7152)),
                    vmulq_n_f32(f2, 0.0722),
                );
                if th_on {
                    let ad = vabsq_f32(d);
                    let scaled = vmulq_f32(d, vdivq_f32(ad, thv));
                    d = vbslq_f32(vcgtq_f32(thv, ad), scaled, d);
                }
                let a = vmulq_f32(vmulq_n_f32(edge, self.amount), d);
                let damp = vmulq_n_f32(vsubq_f32(one, edge), GRAIN_DAMP);
                let v = vld3q_f32(p.add(x) as *const f32);
                let out = float32x4x3_t(
                    clamp01_4(vsubq_f32(
                        vaddq_f32(v.0, a),
                        vmulq_f32(damp, vsubq_f32(w0, f0)),
                    )),
                    clamp01_4(vsubq_f32(
                        vaddq_f32(v.1, a),
                        vmulq_f32(damp, vsubq_f32(w1, f1)),
                    )),
                    clamp01_4(vsubq_f32(
                        vaddq_f32(v.2, a),
                        vmulq_f32(damp, vsubq_f32(w2, f2)),
                    )),
                );
                vst3q_f32(p.add(x) as *mut f32, out);
                x += 4;
            }
        }
        if x < n {
            self.scalar_row(row, x, n);
        }
    }
}

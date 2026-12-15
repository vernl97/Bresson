//! Rim points of a spot or stroke and the inverse-square seeded Poisson sum.
//!
//! The rim is stored channel-planar so four points at a time can be loaded
//! into NEON lanes. Summation order across the four lanes differs from the
//! scalar order only by float rounding; every lane's kernel arithmetic is the
//! same expression.

/// Borrowed channel-planar rim: point coordinates and the three density
/// differences seeded from the rim.
pub(super) struct RimView<'a> {
    pub(super) x: &'a [f32],
    pub(super) y: &'a [f32],
    pub(super) d: [&'a [f32]; 3],
}

/// Owned channel-planar rim for strokes (whose length is dynamic).
pub(super) struct Rim {
    x: Vec<f32>,
    y: Vec<f32>,
    d: [Vec<f32>; 3],
}

impl Rim {
    pub(super) fn from_points(points: &[([f32; 2], [f32; 3])]) -> Self {
        let n = points.len();
        let mut x = Vec::with_capacity(n);
        let mut y = Vec::with_capacity(n);
        let mut d = [
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        ];
        for (q, dq) in points {
            x.push(q[0]);
            y.push(q[1]);
            for c in 0..3 {
                d[c].push(dq[c]);
            }
        }
        Self { x, y, d }
    }

    pub(super) fn view(&self) -> RimView<'_> {
        RimView {
            x: &self.x,
            y: &self.y,
            d: [&self.d[0], &self.d[1], &self.d[2]],
        }
    }
}

/// Sum over the rim of `num / (|q - p|² + eps)` and the same-weighted
/// density differences. `num` is the per-pixel Poisson numerator (1 for a
/// stroke, `1 - rho²` for a disc).
pub(super) fn accumulate(
    rim: &RimView<'_>,
    px: f32,
    py: f32,
    num: f32,
    eps: f32,
) -> ([f32; 3], f32) {
    let n = rim.x.len();
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::*;
        if n >= 4 {
            let full = n & !3;
            // SAFETY: the planar arrays all have length `n`; chunks read four
            // contiguous floats and stay within `..full`.
            unsafe {
                let pxv = vdupq_n_f32(px);
                let pyv = vdupq_n_f32(py);
                let numv = vdupq_n_f32(num);
                let epsv = vdupq_n_f32(eps);
                let mut s = vdupq_n_f32(0.0);
                let mut a0 = vdupq_n_f32(0.0);
                let mut a1 = vdupq_n_f32(0.0);
                let mut a2 = vdupq_n_f32(0.0);
                let mut i = 0;
                while i < full {
                    let qx = vld1q_f32(rim.x.as_ptr().add(i));
                    let qy = vld1q_f32(rim.y.as_ptr().add(i));
                    let ex = vsubq_f32(qx, pxv);
                    let ey = vsubq_f32(qy, pyv);
                    let dist2 = vaddq_f32(vaddq_f32(vmulq_f32(ex, ex), vmulq_f32(ey, ey)), epsv);
                    let k = vdivq_f32(numv, dist2);
                    s = vaddq_f32(s, k);
                    a0 = vaddq_f32(a0, vmulq_f32(k, vld1q_f32(rim.d[0].as_ptr().add(i))));
                    a1 = vaddq_f32(a1, vmulq_f32(k, vld1q_f32(rim.d[1].as_ptr().add(i))));
                    a2 = vaddq_f32(a2, vmulq_f32(k, vld1q_f32(rim.d[2].as_ptr().add(i))));
                    i += 4;
                }
                let mut sum = vaddvq_f32(s);
                let mut diff = [vaddvq_f32(a0), vaddvq_f32(a1), vaddvq_f32(a2)];
                while i < n {
                    let ex = rim.x[i] - px;
                    let ey = rim.y[i] - py;
                    let k = num / (ex * ex + ey * ey + eps);
                    sum += k;
                    for c in 0..3 {
                        diff[c] += k * rim.d[c][i];
                    }
                    i += 1;
                }
                return (diff, sum);
            }
        }
    }
    let mut sum = 0.0f32;
    let mut diff = [0.0f32; 3];
    for i in 0..n {
        let ex = rim.x[i] - px;
        let ey = rim.y[i] - py;
        let k = num / (ex * ex + ey * ey + eps);
        sum += k;
        for c in 0..3 {
            diff[c] += k * rim.d[c][i];
        }
    }
    (diff, sum)
}

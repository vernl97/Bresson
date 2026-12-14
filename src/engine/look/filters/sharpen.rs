//! Grain-aware sharpening: the fine and wide detail bands whose local RGB
//! correlation separates edges from uncorrelated film grain.

use rayon::prelude::*;

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::float32x4_t;

use super::kernel::{Kernel, Plane};
use crate::engine::color::luma;
use crate::engine::presets::SharpenDef;

/// Rows of sharpening scratch the banded passes aim for, in bytes (the six
/// blurred covariances). Small enough that a band's working set stays near a
/// laptop's L2 cache; measured fastest of 2, 4 and 8 MB on an M3.
pub(super) const BAND_BYTES: usize = 8 << 20;
/// Fewest rows in a sharpening band.
pub(super) const BAND_MIN: usize = 16;
/// Most rows in a sharpening band.
pub(super) const BAND_MAX: usize = 256;

/// Grain-aware sharpening on encoded output pixels, after the Frontier's
/// Hyper Sharpness (Fuji, US 6,445,831 / US 5,739,922). Detail is split
/// into a fine band (edges, at the radius) and a middle band (two to three
/// times coarser, where film grain sits). An edge shows in all three
/// channels at once; grain does not, because each dye layer has its own
/// grain. So the local red-green-blue correlation of the bands says how
/// much of a pixel's detail is edge: edges are sharpened (luminance, like
/// an unsharp mask), grain-only areas get their middle band softened a
/// little instead. `scale` < 1 shrinks the radius for downscaled previews.
pub fn sharpen(data: &mut [[f32; 3]], w: usize, h: usize, def: SharpenDef, scale: f32) {
    let radius = def.radius * scale;
    if radius < 0.35 || w == 0 || h == 0 {
        return;
    }
    let fine_k = Kernel::new(radius).unwrap_or_else(Kernel::identity);
    let wide_k = Kernel::new(radius * GRAIN_SCALE).unwrap_or_else(Kernel::identity);
    // The wide band's blur and the covariance window share a sigma, so its
    // reach is also the halo every stage needs.
    let reach = wide_k.r.max(0) as usize;
    let band = (BAND_BYTES / (24 * w))
        .min(BAND_MAX)
        .max(BAND_MIN.max(4 * reach + 16))
        .min(h);
    sharpen_banded(data, w, h, def, &fine_k, &wide_k, band);
}

/// The banded sharpening passes. `band` is the rows of output a group
/// handles; the tests shrink it to walk the band boundaries.
pub(super) fn sharpen_banded(
    data: &mut [[f32; 3]],
    w: usize,
    h: usize,
    def: SharpenDef,
    fine_k: &Kernel,
    wide_k: &Kernel,
    band: usize,
) {
    let reach = wide_k.r.max(0) as usize;
    // A band always covers the halo, so the originals a later band's halo
    // reads are all in this band and can be kept aside whole.
    let band = band.max(2 * reach).min(h);
    let th = def.threshold;
    // Originals of the rows both stages of a band reach back into: the wide
    // band's halo, and the halo of the blurs that build it.
    let halo = 2 * reach;
    let mut keep = vec![[0.0f32; 3]; w * if band < h { halo } else { 0 }];
    let (mut keep_from, mut keep_len) = (0usize, 0usize);
    // Band scratch, reused band to band: the three channels' originals, one
    // horizontal pass, the fine and wide bands and the six covariances.
    let mut ch: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::new());
    let mut tmp = Vec::new();
    let mut fine: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::new());
    let mut wide: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::new());
    let mut cov: [Vec<f32>; 6] = std::array::from_fn(|_| Vec::new());
    let mut y0 = 0;
    while y0 < h {
        let y1 = (y0 + band).min(h);
        // Rows of the fine and grain bands this group needs: the wide blur
        // has the larger reach, and the covariance window shares its sigma.
        let b0 = y0.saturating_sub(reach);
        let b1 = (y1 + reach).min(h);
        let first = b0.saturating_sub(reach);
        let last = (b1 + reach).min(h);
        {
            let src = &data[..];
            let kept = &keep[..];
            // One contiguous copy of the rows every stage reads, all three
            // channels split out in a single pass over the picture. Rows the
            // previous band already overwrote come from the kept copies; the
            // source is chosen once per row, not once per pixel.
            let rows = last - first;
            for buf in &mut ch {
                buf.resize(w * rows, 0.0);
            }
            let [c0, c1, c2] = &mut ch;
            c0.par_chunks_mut(w)
                .zip(c1.par_chunks_mut(w))
                .zip(c2.par_chunks_mut(w))
                .enumerate()
                .for_each(|(i, ((r0, r1), r2))| {
                    let y = first + i;
                    let row = if y >= keep_from && y < keep_from + keep_len {
                        &kept[(y - keep_from) * w..][..w]
                    } else {
                        &src[y * w..][..w]
                    };
                    split_row(row, r0, r1, r2);
                });
        }
        // The fine band only feeds the output rows; the wide band also covers
        // the halo the covariances read.
        for c in 0..3 {
            let plane = Plane {
                data: &ch[c][..],
                w,
                h,
                base: first,
            };
            fine_k.detail_into(&plane, y0, y1, &mut tmp, &mut fine[c]);
            wide_k.detail_into(&plane, b0, b1, &mut tmp, &mut wide[c]);
        }
        // Local (co)variances of the wide bands, over this band's output.
        for (p, &(a, b)) in [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (0, 2)]
            .iter()
            .enumerate()
        {
            // Product of the two bands and its blur, a row of products at a
            // time; the taps pay for a row, not for two whole bands.
            wide_k.row_pass_prod_into(&wide[a], &wide[b], w, &mut tmp);
            let hpass = Plane {
                data: &tmp[..],
                w,
                h,
                base: b0,
            };
            cov[p].resize(w * (y1 - y0), 0.0);
            wide_k.col_pass_into(&hpass, y0, None, &mut cov[p]);
        }
        // The next band's halo still has to see the originals of these rows.
        if y1 < h {
            keep_from = y1.saturating_sub(halo);
            keep_len = y1 - keep_from;
            for (i, row) in data[keep_from * w..y1 * w].chunks(w).enumerate() {
                keep[i * w..(i + 1) * w].copy_from_slice(row);
            }
        }
        data[y0 * w..y1 * w]
            .par_chunks_mut(w)
            .enumerate()
            .for_each(|(i, row)| {
                let l = (y0 - b0 + i) * w;
                let m = i * w;
                // Whole rows of scratch, hoisted so the pixel loop sees
                // fixed-length slices and the bounds checks drop away.
                let combine = Combine {
                    cov: std::array::from_fn(|p| &cov[p][m..m + w]),
                    fine: std::array::from_fn(|c| &fine[c][m..m + w]),
                    wide: std::array::from_fn(|c| &wide[c][l..l + w]),
                    amount: def.amount,
                    threshold: th,
                };
                combine.row(row);
            });
        y0 = y1;
    }
}

/// Split one interleaved RGB row into three channel rows.
#[cfg(target_arch = "aarch64")]
fn split_row(src: &[[f32; 3]], r0: &mut [f32], r1: &mut [f32], r2: &mut [f32]) {
    use std::arch::aarch64::*;
    let n = src.len();
    let p = src.as_ptr() as *const f32;
    let (d0, d1, d2) = (r0.as_mut_ptr(), r1.as_mut_ptr(), r2.as_mut_ptr());
    let mut x = 0;
    // SAFETY: x + 4 <= n, so the loads/stores cover four whole pixels inside
    // the source and destination rows; the tail stays inside as well.
    unsafe {
        while x + 4 <= n {
            let v = vld3q_f32(p.add(x * 3));
            vst1q_f32(d0.add(x), v.0);
            vst1q_f32(d1.add(x), v.1);
            vst1q_f32(d2.add(x), v.2);
            x += 4;
        }
        while x < n {
            let v = *src.get_unchecked(x);
            *d0.add(x) = v[0];
            *d1.add(x) = v[1];
            *d2.add(x) = v[2];
            x += 1;
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn split_row(src: &[[f32; 3]], r0: &mut [f32], r1: &mut [f32], r2: &mut [f32]) {
    for x in 0..src.len() {
        let p = src[x];
        r0[x] = p[0];
        r1[x] = p[1];
        r2[x] = p[2];
    }
}

/// Row slices and parameters of the final sharpen combine.
struct Combine<'a> {
    cov: [&'a [f32]; 6],
    fine: [&'a [f32]; 3],
    wide: [&'a [f32]; 3],
    amount: f32,
    threshold: f32,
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
    fn row(&self, row: &mut [[f32; 3]]) {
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

/// The grain band's blur, in multiples of the sharpening radius.
pub(super) const GRAIN_SCALE: f32 = 2.5;
/// Share of the grain band taken out where there is no edge.
pub(super) const GRAIN_DAMP: f32 = 0.25;

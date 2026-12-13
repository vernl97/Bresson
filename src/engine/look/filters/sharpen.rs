//! Grain-aware sharpening: the fine and wide detail bands whose local RGB
//! correlation separates edges from uncorrelated film grain.

use rayon::prelude::*;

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
            // The originals: rows the previous band already overwrote come
            // from the copies kept for that reason.
            let orig = |y: usize, x: usize| -> [f32; 3] {
                if y >= keep_from && y < keep_from + keep_len {
                    kept[(y - keep_from) * w + x]
                } else {
                    src[y * w + x]
                }
            };
            // One contiguous copy of the rows every stage reads, all three
            // channels split out in a single pass over the picture.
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
                    for x in 0..w {
                        let p = orig(y, x);
                        r0[x] = p[0];
                        r1[x] = p[1];
                        r2[x] = p[2];
                    }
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
                let [c0, c1, c2] = [&cov[0][m..m + w], &cov[1][m..m + w], &cov[2][m..m + w]];
                let [c3, c4, c5] = [&cov[3][m..m + w], &cov[4][m..m + w], &cov[5][m..m + w]];
                let [f0, f1, f2] = [&fine[0][m..m + w], &fine[1][m..m + w], &fine[2][m..m + w]];
                let [w0, w1, w2] = [&wide[0][l..l + w], &wide[1][l..l + w], &wide[2][l..l + w]];
                let corr = |xy: f32, xx: f32, yy: f32| xy / (xx * yy).sqrt().max(1e-12);
                for (x, p) in row.iter_mut().enumerate() {
                    let r = (corr(c3[x], c0[x], c1[x])
                        + corr(c4[x], c1[x], c2[x])
                        + corr(c5[x], c0[x], c2[x]))
                        / 3.0;
                    // 0 for grain (uncorrelated) … 1 for an edge.
                    let t = ((r - 0.3) / 0.5).clamp(0.0, 1.0);
                    let edge = t * t * (3.0 - 2.0 * t);
                    let f = [f0[x], f1[x], f2[x]];
                    let mid = [w0[x] - f0[x], w1[x] - f1[x], w2[x] - f2[x]];
                    let mut d = luma(f);
                    if th > 0.0 && d.abs() < th {
                        d *= d.abs() / th;
                    }
                    let a = def.amount * edge * d;
                    for c in 0..3 {
                        p[c] = (p[c] + a - GRAIN_DAMP * (1.0 - edge) * mid[c]).clamp(0.0, 1.0);
                    }
                }
            });
        y0 = y1;
    }
}

/// The grain band's blur, in multiples of the sharpening radius.
pub(super) const GRAIN_SCALE: f32 = 2.5;
/// Share of the grain band taken out where there is no edge.
pub(super) const GRAIN_DAMP: f32 = 0.25;

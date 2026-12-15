//! The banded sharpening passes: row strips, detail bands and covariances.

use rayon::prelude::*;

use super::super::kernel::{Kernel, Plane};
use super::{Combine, split_row};
use crate::engine::presets::SharpenDef;

/// The banded sharpening passes. `band` is the rows of output a group
/// handles; the tests shrink it to walk the band boundaries.
pub(in crate::engine::look::filters) fn sharpen_banded(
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

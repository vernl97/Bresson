use rayon::prelude::*;

use crate::engine::pipeline::Negative;

use super::box_blur::{BoxBlur, at, col_pass, row_pass};

/// Guide statistics of one row: luma, its square, the two colour differences
/// and their products with luma.
fn stats_row(p: &[[f32; 3]], out: &mut [[f32; 6]], yw: [f32; 3]) {
    for (o, p) in out.iter_mut().zip(p) {
        let i = p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];
        let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
        *o = [i, i * i, c1, c2, i * c1, i * c2];
    }
}

/// Guided-filter coefficients `a1, b1, a2, b2` from the blurred statistics.
fn coef_row(m: &[[f32; 6]], out: &mut [[f32; 4]], eps: f32) {
    for (o, m) in out.iter_mut().zip(m) {
        let var = (m[1] - m[0] * m[0]).max(0.0) + eps;
        let a1 = (m[4] - m[0] * m[2]) / var;
        let a2 = (m[5] - m[0] * m[3]) / var;
        *o = [a1, m[2] - a1 * m[0], a2, m[3] - a2 * m[0]];
    }
}

/// The guided filter, band by band. Each band holds the horizontally blurred
/// statistics and coefficients for its rows plus the halo the vertical pass
/// reads. A band's window ends `halo` rows below it, and the next band's
/// window starts `halo` rows above its own first row, so the two overlap by
/// `2 * halo` rows: those are carried across instead of being blurred twice,
/// which also means no original has to be kept aside for a later band.
pub(super) fn blur_guided(
    neg: &mut Negative,
    b: BoxBlur,
    eps: f32,
    mix: f32,
    yw: [f32; 3],
    band: usize,
) {
    let (w, h) = (neg.width, neg.height);
    let halo = 2 * b.outer;
    // A band always covers the halo, so it carries the whole overlap itself.
    let band = band.max(halo).min(h);
    let mut rows6 = vec![[0.0f32; 6]; w * (band + 2 * halo)];
    let mut rows4 = vec![[0.0f32; 4]; w * (band + halo)];
    let mut y0 = 0;
    let mut first = true;
    // The previous band's window, whose tail this band's window starts with.
    let (mut prev_n6, mut prev_n4) = (0usize, 0usize);
    while y0 < h {
        let y1 = (y0 + band).min(h);
        let nrows = y1 - y0;
        let first6 = y0 as isize - halo as isize;
        let first4 = y0 as isize - b.outer as isize;
        let n6 = nrows + 2 * halo;
        let n4 = nrows + halo;
        // The window's first `2 * halo` rows are image rows `y0 - halo` up to
        // `y0 + halo`; the previous band blurred exactly those rows, before
        // the smoothed pixels below `y0` were written. Every row left to
        // compute starts at `y0 + halo`, which nothing has overwritten yet.
        let (start6, start4) = if first { (0, 0) } else { (2 * halo, halo) };
        if !first {
            rows6.copy_within((prev_n6 - 2 * halo) * w..prev_n6 * w, 0);
        }
        // Horizontal pass, fed straight from the guide statistics.
        {
            let src = &neg.data[..];
            rows6[start6 * w..n6 * w]
                .par_chunks_mut(w)
                .enumerate()
                .for_each_init(
                    || vec![[0.0f32; 6]; w],
                    |stats, (i, out)| {
                        let gy = at(first6 + (start6 + i) as isize, h);
                        stats_row(&src[gy * w..(gy + 1) * w], stats, yw);
                        row_pass(stats, out, b);
                    },
                );
        }
        // Coefficients from the vertical pass, then their own horizontal pass.
        if !first {
            rows4.copy_within((prev_n4 - halo) * w..prev_n4 * w, 0);
        }
        {
            let blurred = &rows6[..n6 * w];
            rows4[start4 * w..n4 * w]
                .par_chunks_mut(w)
                .enumerate()
                .for_each_init(
                    || (vec![[0.0f32; 6]; w], vec![[0.0f32; 4]; w]),
                    |(m, coef), (i, out)| {
                        let gy = at(first4 + (start4 + i) as isize, h);
                        col_pass(blurred, w, first6, gy, h, b, m);
                        coef_row(m, coef, eps);
                        row_pass(coef, out, b);
                    },
                );
        }
        // Vertical pass, then the colour rebuild in place.
        {
            let coef = &rows4[..n4 * w];
            neg.data[y0 * w..y1 * w]
                .par_chunks_mut(w)
                .enumerate()
                .for_each_init(
                    || vec![[0.0f32; 4]; w],
                    |c, (i, row)| {
                        col_pass(coef, w, first4, y0 + i, h, b, c);
                        for (p, c) in row.iter_mut().zip(c.iter()) {
                            let i = p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];
                            let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
                            let c1 = c1 + (c[0] * i + c[1] - c1) * mix;
                            let c2 = c2 + (c[2] * i + c[3] - c2) * mix;
                            // Back to RGB with luma unchanged:
                            // i = yw·(g + c1, g, g + c2).
                            let g = i - yw[0] * c1 - yw[2] * c2;
                            *p = [g + c1, g, g + c2];
                        }
                    },
                );
        }
        prev_n6 = n6;
        prev_n4 = n4;
        first = false;
        y0 = y1;
    }
}

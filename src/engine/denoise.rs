//! Chroma noise reduction on the prepared negative.
//!
//! Film grain and sensor noise put blotches of colour into flat areas, worst
//! in thin shadows. The density is split into luma (the weighted sum the
//! monochrome model uses) and two colour differences (R − G, B − G). Only the
//! colour differences are smoothed, with a guided filter (He, Sun & Tang,
//! 2010) that takes luma as its guide: in a flat area the colour becomes its
//! local mean, and across a luma edge it follows the edge, so colour does not
//! bleed from one object into the next. Luma is rebuilt exactly as it was, so
//! grain and detail keep their sharpness.
//!
//! The radius is set in full-resolution pixels and scaled to the buffer, so
//! a downscaled preview smooths the same share of the picture as the export.
//! It stays fractional (the box's outermost taps weighted by the fraction),
//! so a small preview follows the slider smoothly instead of in whole-pixel
//! steps.
//!
//! The two box passes are fused around a band of rows: the guide statistics
//! are built row by row straight into the horizontal pass, the filter
//! coefficients (`a`, `b`) are computed from the vertically blurred
//! statistics as that row is consumed, and the smoothed colour is written
//! back where the row is read. Only the horizontal results for one band (plus
//! the halo the vertical pass reaches into) are alive at a time, and the halo
//! rows a band shares with the next are carried across instead of blurred
//! twice, so a 16 MP frame keeps a few megabytes of scratch instead of six
//! full-frame arrays. The arithmetic and its per-element order are unchanged.

use rayon::prelude::*;

use super::pipeline::{DENSITY_WEIGHTS, Negative};

/// Box radius in full-resolution pixels at 0 and at 100.
const RADIUS_MIN: f32 = 1.0;
const RADIUS_MAX: f32 = 8.0;
/// Luma step (D) the filter counts as an edge, at 0 and at 100: larger
/// amounts smooth colour across fainter luma detail.
const EDGE_MIN: f32 = 0.03;
const EDGE_MAX: f32 = 0.06;
/// Buffer radius below which the filter is skipped: its effect is
/// negligible there (it vanishes as the radius goes to 0).
const RADIUS_SKIP: f32 = 0.05;
/// Amount up to which the filtered colour fades in (at the smallest radii);
/// above it the radius grows.
const FADE_IN: f32 = 25.0;
/// Scratch the banded passes aim for, in bytes (two multi-channel row bands).
/// Measured on a 16 MP frame: shrinking this to 4 MiB (the vertical pass's
/// working set then fits L2) costs 12-30 %, because the extra bands pay for
/// more halo carry and setup than the cache saves; 16 MiB stays fastest.
const BAND_BYTES: usize = 16 << 20;
/// Horizontal strip of the vertical pass, in floats: 4 KiB, so the output
/// accumulator stays in L1d across every tap of the window.
const STRIP: usize = 1024;
/// Fewest rows in a band, however narrow the picture.
const BAND_MIN: usize = 16;
/// Most rows in a band: beyond this the halo reload costs more than the
/// cache saves.
const BAND_MAX: usize = 512;

/// Smooth the colour noise of `neg` by `amount` (0..=100). `scale` is the
/// buffer's size relative to full resolution (1 = full size).
pub fn chroma(neg: &mut Negative, amount: f32, scale: f32) {
    let (w, h) = (neg.width, neg.height);
    let Some((b, eps, mix)) = filter_params(amount, scale, w, h) else {
        return;
    };
    blur_guided(neg, b, eps, mix, DENSITY_WEIGHTS, band_rows(w, h, b.outer));
}

/// The box, its regularisation and the fade-in mix for `amount` on a buffer
/// `scale` of full resolution; `None` when the filter does nothing there.
fn filter_params(amount: f32, scale: f32, w: usize, h: usize) -> Option<(BoxBlur, f32, f32)> {
    let t = (amount / 100.0).clamp(0.0, 1.0);
    if t <= 0.0 || w == 0 || h == 0 {
        return None;
    }
    let r = ((RADIUS_MIN + (RADIUS_MAX - RADIUS_MIN) * t) * scale).min((w.max(h) / 2) as f32);
    if r.is_nan() || r < RADIUS_SKIP {
        return None;
    }
    let edge = EDGE_MIN + (EDGE_MAX - EDGE_MIN) * t;
    Some((BoxBlur::new(r), edge * edge, (amount / FADE_IN).min(1.0)))
}

/// Rows per band: the two row bands stay near `BAND_BYTES`, and a band is
/// wide enough that the halo reload is a small share of it.
fn band_rows(w: usize, h: usize, outer: usize) -> usize {
    (BAND_BYTES / (40 * w))
        .min(BAND_MAX)
        .max(BAND_MIN.max(4 * outer + 16))
        .min(h)
}

/// Geometry of a fractional box: the taps that weigh 1 on each side, the tap
/// distance of the fractional pair, its weight and the box's total weight.
#[derive(Clone, Copy)]
struct BoxBlur {
    inner: usize,
    outer: usize,
    frac: f32,
    norm: f32,
}

impl BoxBlur {
    fn new(r: f32) -> Self {
        let inner = r.floor() as usize;
        let frac = r.fract();
        Self {
            inner,
            outer: inner + 1,
            frac,
            norm: (2 * inner + 1) as f32 + 2.0 * frac,
        }
    }
}

/// `i` clamped into `0..len`.
fn at(i: isize, len: usize) -> usize {
    i.clamp(0, len as isize - 1) as usize
}

/// One pixel of the horizontal pass where the window reaches past an end of
/// the row, so its taps are clamped like the whole-frame pass's.
#[inline]
fn row_tap<const N: usize>(
    src: &[[f32; N]],
    x: usize,
    w: usize,
    acc: &mut [f32; N],
    out: &mut [[f32; N]],
    b: BoxBlur,
) {
    let xi = x as isize;
    let (ri, ro) = (b.inner as isize, b.outer as isize);
    let (lo, hi) = (src[at(xi - ro, w)], src[at(xi + ro, w)]);
    let o = &mut out[x];
    for c in 0..N {
        o[c] = (acc[c] + b.frac * (lo[c] + hi[c])) / b.norm;
    }
    // The tap added on the right is the same sample as `hi`.
    let sub = src[at(xi - ri, w)];
    for c in 0..N {
        acc[c] += hi[c] - sub[c];
    }
}

/// One row of the horizontal pass: the running sum of the whole taps, plus
/// the fractional pair, divided by the box's weight. The running sum's order
/// (`acc += add - sub`) is part of the output and must not change.
fn row_pass<const N: usize>(src: &[[f32; N]], out: &mut [[f32; N]], b: BoxBlur) {
    let w = src.len();
    let ri = b.inner as isize;
    let mut acc = [0.0f32; N];
    for k in -ri..=ri {
        let v = src[at(k, w)];
        for c in 0..N {
            acc[c] += v[c];
        }
    }
    // The window only reaches past an end of the row on the border, so the
    // row is walked as three runs and only the borders pay for a clamp.
    let left_end = b.outer.min(w);
    let right_start = w.saturating_sub(b.outer).max(left_end);
    for x in 0..left_end {
        row_tap(src, x, w, &mut acc, out, b);
    }
    if left_end < right_start {
        let lo_s = &src[left_end - b.outer..right_start - b.outer];
        let hi_s = &src[left_end + b.outer..right_start + b.outer];
        let sub_s = &src[left_end - b.inner..right_start - b.inner];
        let out_s = &mut out[left_end..right_start];
        let (frac, norm) = (b.frac, b.norm);
        for (((o, lo), hi), sub) in out_s.iter_mut().zip(lo_s).zip(hi_s).zip(sub_s) {
            for c in 0..N {
                o[c] = (acc[c] + frac * (lo[c] + hi[c])) / norm;
            }
            for c in 0..N {
                acc[c] += hi[c] - sub[c];
            }
        }
    }
    for x in right_start..w {
        row_tap(src, x, w, &mut acc, out, b);
    }
}

/// One horizontally blurred row of `rows` as a flat run of channels.
fn flat_row<const N: usize>(rows: &[[f32; N]], local: usize, w: usize) -> &[f32] {
    bytemuck::cast_slice(&rows[local * w..(local + 1) * w])
}

/// One horizontal strip of a row of `rows`, as a flat run of channels.
#[inline]
fn flat_strip<const N: usize>(
    rows: &[[f32; N]],
    local: usize,
    w: usize,
    x0: usize,
    x1: usize,
) -> &[f32] {
    &flat_row(rows, local, w)[x0..x1]
}

/// One row of the vertical pass over `rows`, a band of horizontally blurred
/// rows whose first one is image row `base`. Rows of the image are clamped at
/// the edges and summed in the same order as a full-frame pass.
///
/// The row is walked flat (channels of one row are summed at once) in strips
/// small enough that the accumulator stays in L1d, and four interior taps at
/// a time so its load/store traffic is shared four ways. Both the strip and
/// the four-way unroll keep the per-element accumulation order of four
/// sequential `+=` steps, so the bits are unchanged.
fn col_pass<const N: usize>(
    rows: &[[f32; N]],
    w: usize,
    base: isize,
    y: usize,
    h: usize,
    b: BoxBlur,
    out: &mut [[f32; N]],
) {
    let out_f: &mut [f32] = bytemuck::cast_slice_mut(out);
    let local = |k: isize| (at(y as isize + k, h) as isize - base) as usize;
    let (ri, ro) = (b.inner as isize, b.outer as isize);
    let (frac, norm) = (b.frac, b.norm);
    let n = out_f.len();
    let mut x0 = 0;
    while x0 < n {
        let x1 = (x0 + STRIP).min(n);
        let dst = &mut out_f[x0..x1];
        dst.fill(0.0);
        if frac != 0.0 {
            let top = flat_strip(rows, local(-ro), w, x0, x1);
            for (o, &v) in dst.iter_mut().zip(top) {
                *o += frac * v;
            }
        }
        let mut k = -ri;
        while k + 3 <= ri {
            let r0 = flat_strip(rows, local(k), w, x0, x1);
            let r1 = flat_strip(rows, local(k + 1), w, x0, x1);
            let r2 = flat_strip(rows, local(k + 2), w, x0, x1);
            let r3 = flat_strip(rows, local(k + 3), w, x0, x1);
            for ((((o, &v0), &v1), &v2), &v3) in dst.iter_mut().zip(r0).zip(r1).zip(r2).zip(r3) {
                *o = (((*o + v0) + v1) + v2) + v3;
            }
            k += 4;
        }
        while k < ri {
            let r0 = flat_strip(rows, local(k), w, x0, x1);
            let r1 = flat_strip(rows, local(k + 1), w, x0, x1);
            for ((o, &v0), &v1) in dst.iter_mut().zip(r0).zip(r1) {
                *o = (*o + v0) + v1;
            }
            k += 2;
        }
        if k <= ri {
            let r = flat_strip(rows, local(k), w, x0, x1);
            for (o, &v) in dst.iter_mut().zip(r) {
                *o += v;
            }
        }
        if frac != 0.0 {
            let bottom = flat_strip(rows, local(ro), w, x0, x1);
            for (o, &v) in dst.iter_mut().zip(bottom) {
                *o += frac * v;
            }
        }
        for o in dst.iter_mut() {
            *o /= norm;
        }
        x0 = x1;
    }
}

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
fn blur_guided(neg: &mut Negative, b: BoxBlur, eps: f32, mix: f32, yw: [f32; 3], band: usize) {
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

/// The whole-frame box blur the banded passes replace, kept for the tests
/// that pin their arithmetic.
#[cfg(test)]
fn box_blur<const N: usize>(data: &[[f32; N]], w: usize, h: usize, r: f32) -> Vec<[f32; N]> {
    let b = BoxBlur::new(r);
    let mut tmp = vec![[0.0f32; N]; w * h];
    tmp.par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, out)| row_pass(&data[y * w..(y + 1) * w], out, b));
    let mut out = vec![[0.0f32; N]; w * h];
    out.par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, o)| col_pass(&tmp, w, 0, y, h, b, o));
    out
}

#[cfg(test)]
mod reference {
    //! The exporter's previous implementations, kept verbatim (private to the
    //! tests) so the rewritten passes can be shown to produce the same bits.

    use super::*;

    /// Mean over a box of radius `r` (fractional), edges replicated, of every
    /// channel. Taps within `⌊r⌋` weigh 1 and the two at `⌊r⌋ + 1` weigh the
    /// fraction, so the box grows continuously from a single pixel at 0.
    pub(super) fn box_blur<const N: usize>(
        data: &[[f32; N]],
        w: usize,
        h: usize,
        r: f32,
    ) -> Vec<[f32; N]> {
        let (r, f) = (r.floor() as usize, r.fract());
        let n = (2 * r + 1) as f32 + 2.0 * f;
        let at = |i: isize, len: usize| i.clamp(0, len as isize - 1) as usize;
        let (ri, ro) = (r as isize, r as isize + 1);
        // Rows: running sum.
        let mut tmp = vec![[0.0f32; N]; w * h];
        tmp.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
            let row = &data[y * w..(y + 1) * w];
            let mut acc = [0.0f32; N];
            for k in -ri..=ri {
                let v = row[at(k, w)];
                for c in 0..N {
                    acc[c] += v[c];
                }
            }
            for (x, o) in out.iter_mut().enumerate() {
                let xi = x as isize;
                let (lo, hi) = (row[at(xi - ro, w)], row[at(xi + ro, w)]);
                for c in 0..N {
                    o[c] = (acc[c] + f * (lo[c] + hi[c])) / n;
                }
                let (add, sub) = (row[at(xi + ro, w)], row[at(xi - ri, w)]);
                for c in 0..N {
                    acc[c] += add[c] - sub[c];
                }
            }
        });
        // Columns: sum of the rows in the window, row by row (contiguous).
        let mut out = vec![[0.0f32; N]; w * h];
        out.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
            for k in -ro..=ro {
                let wk = if k.abs() == ro { f } else { 1.0 };
                if wk == 0.0 {
                    continue;
                }
                let yy = at(y as isize + k, h);
                for (o, v) in out.iter_mut().zip(&tmp[yy * w..(yy + 1) * w]) {
                    for (o, &v) in o.iter_mut().zip(v) {
                        *o += wk * v;
                    }
                }
            }
            for o in out.iter_mut() {
                for o in o.iter_mut() {
                    *o /= n;
                }
            }
        });
        out
    }

    pub(super) fn chroma(neg: &mut Negative, amount: f32, scale: f32) {
        let t = (amount / 100.0).clamp(0.0, 1.0);
        let (w, h) = (neg.width, neg.height);
        if t <= 0.0 || w == 0 || h == 0 {
            return;
        }
        let r = ((RADIUS_MIN + (RADIUS_MAX - RADIUS_MIN) * t) * scale).min((w.max(h) / 2) as f32);
        if r.is_nan() || r < RADIUS_SKIP {
            return;
        }
        let edge = EDGE_MIN + (EDGE_MAX - EDGE_MIN) * t;
        let eps = edge * edge;
        let mix = (amount / FADE_IN).min(1.0);
        let yw = DENSITY_WEIGHTS;
        let luma = |p: &[f32; 3]| p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];

        // Guide I = luma, targets p1 = R − G, p2 = B − G.
        let stats: Vec<[f32; 6]> = neg
            .data
            .par_iter()
            .map(|p| {
                let i = luma(p);
                let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
                [i, i * i, c1, c2, i * c1, i * c2]
            })
            .collect();
        let m = box_blur(&stats, w, h, r);
        let coef: Vec<[f32; 4]> = m
            .par_iter()
            .map(|m| {
                let var = (m[1] - m[0] * m[0]).max(0.0) + eps;
                let a1 = (m[4] - m[0] * m[2]) / var;
                let a2 = (m[5] - m[0] * m[3]) / var;
                [a1, m[2] - a1 * m[0], a2, m[3] - a2 * m[0]]
            })
            .collect();
        let mc = box_blur(&coef, w, h, r);
        neg.data.par_iter_mut().zip(mc).for_each(|(p, c)| {
            let i = luma(p);
            let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
            let c1 = c1 + (c[0] * i + c[1] - c1) * mix;
            let c2 = c2 + (c[2] * i + c[3] - c2) * mix;
            // Back to RGB with luma unchanged: i = yw·(g + c1, g, g + c2).
            let g = i - yw[0] * c1 - yw[2] * c2;
            *p = [g + c1, g, g + c2];
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic noise in −1..1.
    fn noise(i: usize, salt: u32) -> f32 {
        let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297A_2D39);
        x ^= x >> 15;
        x as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn luma(p: [f32; 3]) -> f32 {
        let yw = DENSITY_WEIGHTS;
        p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2]
    }

    /// A 128² patch: left half grey, right half reddish and denser, with
    /// luma grain and independent colour noise.
    fn patch() -> Negative {
        let (w, h) = (128, 128);
        let data = (0..w * h)
            .map(|i| {
                let right = i % w >= w / 2;
                let base = if right {
                    [0.9, 0.6, 0.6]
                } else {
                    [0.5, 0.5, 0.5]
                };
                let grain = 0.02 * noise(i, 1);
                let (cr, cb) = (0.04 * noise(i, 2), 0.04 * noise(i, 3));
                [base[0] + grain + cr, base[1] + grain, base[2] + grain + cb]
            })
            .collect();
        Negative::new(w, h, data)
    }

    /// Deterministic pixels spread over most of 0..1, in all three channels.
    fn random_pixels(w: usize, h: usize, seed: u32) -> Vec<[f32; 3]> {
        (0..w * h)
            .map(|i| {
                let v = |salt: u32| 0.5 + 0.5 * noise(i, salt ^ seed);
                [v(11), v(23), v(37)]
            })
            .collect()
    }

    fn random_negative(w: usize, h: usize, seed: u32) -> Negative {
        Negative::new(w, h, random_pixels(w, h, seed))
    }

    fn same_pixels(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()))
    }

    fn same_channels<const N: usize>(a: &[[f32; N]], b: &[[f32; N]]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()))
    }

    /// Every size, amount and buffer scale produces the same bits as the
    /// unfused implementation it replaced.
    #[test]
    fn chroma_matches_the_reference() {
        let sizes = [(1, 1), (7, 3), (64, 48), (513, 257)];
        let amounts = [0.0, 0.4, 10.0, 25.0, 61.5, 100.0];
        let scales = [1.0, 0.34, 0.01];
        for (w, h) in sizes {
            for (seed, amount) in amounts.iter().enumerate() {
                for scale in scales {
                    let src = random_negative(w, h, seed as u32);
                    let mut old = src.clone();
                    reference::chroma(&mut old, *amount, scale);
                    let mut new = src.clone();
                    chroma(&mut new, *amount, scale);
                    assert!(
                        same_pixels(&old.data, &new.data),
                        "chroma {w}x{h} amount {amount} scale {scale}"
                    );
                }
            }
        }
    }

    /// Forcing narrow bands (the production band is much wider) walks the
    /// band boundaries, the halo kept from the previous band and the edge
    /// clamping many times over.
    #[test]
    fn chroma_bands_match_the_reference() {
        for (w, h) in [(1, 1), (7, 3), (64, 48), (513, 257)] {
            for (seed, amount) in [25.0, 100.0].iter().enumerate() {
                for scale in [1.0, 0.34] {
                    let src = random_negative(w, h, seed as u32);
                    let mut old = src.clone();
                    reference::chroma(&mut old, *amount, scale);
                    let Some((b, eps, mix)) = filter_params(*amount, scale, w, h) else {
                        continue;
                    };
                    for band in [1, 2 * b.outer, 4 * b.outer + 1, 7, 33] {
                        let mut new = src.clone();
                        blur_guided(&mut new, b, eps, mix, DENSITY_WEIGHTS, band);
                        assert!(
                            same_pixels(&old.data, &new.data),
                            "chroma {w}x{h} amount {amount} scale {scale} band {band}"
                        );
                    }
                }
            }
        }
    }

    /// The banded passes call the same arithmetic as the whole-frame box
    /// blur: running row sum, row-by-row column sum, in every channel count
    /// the filter uses.
    #[test]
    fn box_blur_matches_the_reference() {
        for (w, h) in [(1, 1), (7, 3), (64, 48), (513, 257)] {
            for r in [0.0, 0.5, 1.0, 1.999, 3.0, 7.75, 20.25] {
                let data1: Vec<[f32; 1]> = (0..w * h).map(|i| [noise(i, 7)]).collect();
                assert!(
                    same_channels(
                        &reference::box_blur(&data1, w, h, r),
                        &box_blur(&data1, w, h, r)
                    ),
                    "box blur 1ch {w}x{h} r {r}"
                );
                let data4: Vec<[f32; 4]> = (0..w * h)
                    .map(|i| [noise(i, 1), noise(i, 2), noise(i, 3), noise(i, 4)])
                    .collect();
                assert!(
                    same_channels(
                        &reference::box_blur(&data4, w, h, r),
                        &box_blur(&data4, w, h, r)
                    ),
                    "box blur 4ch {w}x{h} r {r}"
                );
                let data6: Vec<[f32; 6]> = (0..w * h)
                    .map(|i| [1, 2, 3, 4, 5, 6].map(|s| noise(i, s)))
                    .collect();
                assert!(
                    same_channels(
                        &reference::box_blur(&data6, w, h, r),
                        &box_blur(&data6, w, h, r)
                    ),
                    "box blur 6ch {w}x{h} r {r}"
                );
            }
        }
    }

    fn chroma_var(neg: &Negative, x0: usize, x1: usize) -> f32 {
        let vals: Vec<f32> = (0..neg.height)
            .flat_map(|y| (x0..x1).map(move |x| (y, x)))
            .map(|(y, x)| {
                let p = neg.data[y * neg.width + x];
                p[0] - p[1]
            })
            .collect();
        let mean = vals.iter().sum::<f32>() / vals.len() as f32;
        vals.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / vals.len() as f32
    }

    #[test]
    fn smooths_colour_and_keeps_luma() {
        let before = patch();
        let mut after = before.clone();
        chroma(&mut after, 25.0, 1.0);
        for (a, b) in before.data.iter().zip(&after.data) {
            assert!((luma(*a) - luma(*b)).abs() < 1e-5, "luma changed");
        }
        let (v0, v1) = (chroma_var(&before, 8, 40), chroma_var(&after, 8, 40));
        assert!(v1 < v0 / 4.0, "colour noise {v0} -> {v1}");
        let mut strong = before.clone();
        chroma(&mut strong, 100.0, 1.0);
        assert!(chroma_var(&strong, 8, 40) < v1, "more amount smooths more");
    }

    #[test]
    fn colour_does_not_bleed_across_an_edge() {
        let mut neg = patch();
        chroma(&mut neg, 100.0, 1.0);
        let w = neg.width;
        // Mean R − G a few pixels each side of the edge stays near its own side's.
        let mean = |x: usize| {
            (0..neg.height)
                .map(|y| {
                    let p = neg.data[y * w + x];
                    p[0] - p[1]
                })
                .sum::<f32>()
                / neg.height as f32
        };
        assert!(
            mean(w / 2 - 3).abs() < 0.05,
            "grey side {}",
            mean(w / 2 - 3)
        );
        assert!(
            (mean(w / 2 + 2) - 0.3).abs() < 0.05,
            "red side {}",
            mean(w / 2 + 2)
        );
    }

    #[test]
    fn nothing_at_zero_or_tiny_scale() {
        let before = patch();
        let mut a = before.clone();
        chroma(&mut a, 0.0, 1.0);
        let mut b = before.clone();
        chroma(&mut b, 100.0, 0.005);
        assert!(a.data == before.data && b.data == before.data);
    }

    /// The box blur at a whole radius is the plain (2r+1)² mean, and between
    /// whole radii it moves smoothly from one to the next.
    #[test]
    fn fractional_box_is_continuous() {
        let (w, h) = (23, 17);
        let d: Vec<[f32; 1]> = (0..w * h).map(|i| [noise(i, 7)]).collect();
        let naive = |r: usize| -> Vec<f32> {
            let n = ((2 * r + 1) * (2 * r + 1)) as f32;
            let ri = r as isize;
            (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as isize, (i / w) as isize);
                    let mut s = 0.0;
                    for dy in -ri..=ri {
                        for dx in -ri..=ri {
                            let xx = (x + dx).clamp(0, w as isize - 1) as usize;
                            let yy = (y + dy).clamp(0, h as isize - 1) as usize;
                            s += d[yy * w + xx][0];
                        }
                    }
                    s / n
                })
                .collect()
        };
        let diff = |a: &[[f32; 1]], b: &[f32]| {
            a.iter()
                .zip(b)
                .map(|(a, b)| (a[0] - b).abs())
                .fold(0.0f32, f32::max)
        };
        for r in 0..4 {
            assert!(
                diff(&box_blur(&d, w, h, r as f32), &naive(r)) < 1e-5,
                "r = {r}"
            );
            let just_below = box_blur(&d, w, h, r as f32 + 0.999);
            assert!(diff(&just_below, &naive(r + 1)) < 0.01, "r = {r}.999");
        }
    }

    /// Small buffers (the editor preview) follow the slider: more amount
    /// always smooths more, with no flat runs between whole-pixel radii.
    #[test]
    fn preview_follows_the_amount() {
        let before = patch();
        let mut last = chroma_var(&before, 8, 40);
        for amount in [3.0, 6.0, 10.0, 20.0, 25.0, 30.0, 40.0, 60.0, 80.0, 100.0] {
            let mut n = before.clone();
            chroma(&mut n, amount, 0.34);
            let v = chroma_var(&n, 8, 40);
            assert!(v < last * 0.99, "amount {amount}: {v} after {last}");
            last = v;
        }
    }
}

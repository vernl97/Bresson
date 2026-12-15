//! Banded separable Gaussian kernel: the plane view and tap passes shared
//! by the blur entry points and by sharpening.

use rayon::prelude::*;

/// Floats per strip of the horizontal and vertical taps. 2 KB keeps a strip's
/// running sums in L1 for the whole tap walk.
const STRIP: usize = 512;

thread_local! {
    /// Reused row buffer for the band-product horizontal pass, one per worker
    /// thread, so each rayon task/band does not allocate its own.
    static PROD_ROW: std::cell::RefCell<Vec<f32>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// One channel of the picture, flat: rows of `w` from image row `base`. `data`
/// may hold only part of the image, which is `h` rows tall.
pub(super) struct Plane<'a> {
    pub(super) data: &'a [f32],
    pub(super) w: usize,
    pub(super) h: usize,
    pub(super) base: usize,
}

/// A normalised one-dimensional Gaussian.
pub(super) struct Kernel {
    /// Taps on each side: `sigma * 3`, rounded up.
    pub(super) r: isize,
    /// Tap weights from `-r` to `r`, normalised to sum 1.
    pub(super) k: Vec<f32>,
}

impl Kernel {
    /// `None` when the blur would do nothing (`sigma <= 0.05`).
    pub(super) fn new(sigma: f32) -> Option<Self> {
        if sigma <= 0.05 {
            return None;
        }
        let r = (sigma * 3.0).ceil() as isize;
        let k: Vec<f32> = (-r..=r)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let ks: f32 = k.iter().sum();
        Some(Self {
            r,
            k: k.iter().map(|v| v / ks).collect(),
        })
    }

    /// The no-op blur as a one-tap kernel, for a stage whose sigma vanishes.
    pub(super) fn identity() -> Self {
        Self { r: 0, k: vec![1.0] }
    }

    /// One horizontal pass over one image row, clamped at the edges.
    ///
    /// The interior walks strips small enough to stay in L1 and folds four
    /// taps per pass over each strip, so a pixel's running sum is loaded and
    /// stored a quarter as often as one tap at a time. Every pixel still adds
    /// its taps left to right, in kernel order, so the sums round exactly as
    /// before.
    fn row_into(&self, src: &[f32], row: &mut [f32]) {
        let w = row.len();
        let r = self.r.max(0) as usize;
        let border = |x: usize| -> f32 {
            let mut acc = 0.0;
            for (o, &k) in self.k.iter().enumerate() {
                let xx = (x as isize + o as isize - self.r).clamp(0, w as isize - 1) as usize;
                acc += src[xx] * k;
            }
            acc
        };
        if w <= 2 * r {
            for (x, v) in row.iter_mut().enumerate() {
                *v = border(x);
            }
            return;
        }
        for (x, v) in row[..r].iter_mut().enumerate() {
            *v = border(x);
        }
        // `x = r + idx` reaches tap `o` at `x + o - r = idx + o`: inside the
        // row, never clamped, so tap `o` covers `src[o..o + len]`.
        let interior = &mut row[r..w - r];
        let len = interior.len();
        let ks = &self.k;
        let n = ks.len();
        // Strip the interior so one strip's sums stay in L1 across every tap,
        // and fold four taps into each pass so the strip is loaded and stored
        // a quarter as often. Each pixel still sums its taps left to right, so
        // the sums round exactly as they did one tap at a time.
        let mut x0 = 0;
        while x0 < len {
            let x1 = (x0 + STRIP).min(len);
            let dst = &mut interior[x0..x1];
            let k0 = ks[0];
            for (o, &v) in dst.iter_mut().zip(&src[x0..x1]) {
                *o = 0.0 + v * k0;
            }
            let mut j = 1;
            while j + 4 <= n {
                let (k0, k1, k2, k3) = (ks[j], ks[j + 1], ks[j + 2], ks[j + 3]);
                let (s0, s1) = (&src[x0 + j..x1 + j], &src[x0 + j + 1..x1 + j + 1]);
                let (s2, s3) = (&src[x0 + j + 2..x1 + j + 2], &src[x0 + j + 3..x1 + j + 3]);
                for ((((o, &v0), &v1), &v2), &v3) in dst.iter_mut().zip(s0).zip(s1).zip(s2).zip(s3)
                {
                    *o = (((*o + v0 * k0) + v1 * k1) + v2 * k2) + v3 * k3;
                }
                j += 4;
            }
            while j < n {
                let k = ks[j];
                for (o, &v) in dst.iter_mut().zip(&src[x0 + j..x1 + j]) {
                    *o += v * k;
                }
                j += 1;
            }
            x0 = x1;
        }
        for (x, v) in row[w - r..].iter_mut().enumerate() {
            *v = border(w - r + x);
        }
    }

    /// Horizontal pass over image rows `first..` of `src`, into `tmp` packed
    /// from the first of them.
    fn row_pass_into(&self, src: &Plane<'_>, first: usize, tmp: &mut [f32]) {
        let w = src.w;
        tmp.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
            let off = (first - src.base + i) * w;
            self.row_into(&src.data[off..off + w], row);
        });
    }

    /// Vertical pass for image rows `out..` of the image, over horizontal
    /// results `tmp` packed from image row `tmp.base`. With `orig`, the row
    /// becomes `orig - blur`, so a band's detail needs no second pass.
    pub(super) fn col_pass_into(
        &self,
        tmp: &Plane<'_>,
        out: usize,
        orig: Option<&Plane<'_>>,
        rows: &mut [f32],
    ) {
        let (w, h) = (tmp.w, tmp.h);
        let ks = &self.k;
        let n = ks.len();
        rows.par_chunks_mut(w).enumerate().for_each_init(
            Vec::new,
            |offs: &mut Vec<usize>, (i, row)| {
                let y = out + i;
                // Each tap's row, resolved once for the whole output row.
                offs.clear();
                for j in 0..n {
                    let yy = (y as isize + j as isize - self.r).clamp(0, h as isize - 1) as usize;
                    offs.push((yy - tmp.base) * w);
                }
                // The detail of this row, if the caller wants `orig - blur`.
                let orig_row = orig.map(|p| &p.data[(y - p.base) * w..][..w]);
                // As in `row_into`, walk strips so the sums stay in L1, and
                // fold four taps per pass so the strip is loaded and stored a
                // quarter as often. Tap order, and so the rounding, is
                // unchanged. With `orig`, the subtraction rides along while
                // the strip is still hot.
                let mut x0 = 0;
                while x0 < w {
                    let x1 = (x0 + STRIP).min(w);
                    let dst = &mut row[x0..x1];
                    let k0 = ks[0];
                    for (o, &v) in dst.iter_mut().zip(&tmp.data[offs[0] + x0..offs[0] + x1]) {
                        *o = 0.0 + v * k0;
                    }
                    let mut j = 1;
                    while j + 4 <= n {
                        let (k0, k1, k2, k3) = (ks[j], ks[j + 1], ks[j + 2], ks[j + 3]);
                        let s0 = &tmp.data[offs[j] + x0..offs[j] + x1];
                        let s1 = &tmp.data[offs[j + 1] + x0..offs[j + 1] + x1];
                        let s2 = &tmp.data[offs[j + 2] + x0..offs[j + 2] + x1];
                        let s3 = &tmp.data[offs[j + 3] + x0..offs[j + 3] + x1];
                        for ((((o, &v0), &v1), &v2), &v3) in
                            dst.iter_mut().zip(s0).zip(s1).zip(s2).zip(s3)
                        {
                            *o = (((*o + v0 * k0) + v1 * k1) + v2 * k2) + v3 * k3;
                        }
                        j += 4;
                    }
                    while j < n {
                        let k = ks[j];
                        let s = &tmp.data[offs[j] + x0..offs[j] + x1];
                        for (o, &v) in dst.iter_mut().zip(s) {
                            *o += v * k;
                        }
                        j += 1;
                    }
                    if let Some(orig_row) = orig_row {
                        for (o, &v) in dst.iter_mut().zip(&orig_row[x0..x1]) {
                            *o = v - *o;
                        }
                    }
                    x0 = x1;
                }
            },
        );
    }

    /// Horizontal pass whose source is the row-wise product of `a` and `b`
    /// (two bands of the same rows), made one row at a time so the products
    /// stay in cache and need no full-band buffer.
    pub(super) fn row_pass_prod_into(&self, a: &[f32], b: &[f32], w: usize, tmp: &mut Vec<f32>) {
        tmp.resize(a.len(), 0.0);
        tmp.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
            PROD_ROW.with(|cell| {
                let mut prod = cell.borrow_mut();
                if prod.len() < w {
                    prod.resize(w, 0.0);
                }
                let buf = &mut prod[..w];
                let off = i * w;
                for ((p, &x), &y) in buf.iter_mut().zip(&a[off..off + w]).zip(&b[off..off + w]) {
                    *p = x * y;
                }
                self.row_into(buf, row);
            });
        });
    }

    /// Blur of `src` for image rows `y0..y1`, into `out` packed from `y0`.
    pub(super) fn blur_into(
        &self,
        src: &Plane<'_>,
        y0: usize,
        y1: usize,
        tmp: &mut Vec<f32>,
        out: &mut Vec<f32>,
    ) {
        self.pass_into(src, y0, y1, None, tmp, out);
    }

    /// Detail of `src` for image rows `y0..y1` (`src - blur`), into `out`.
    pub(super) fn detail_into(
        &self,
        src: &Plane<'_>,
        y0: usize,
        y1: usize,
        tmp: &mut Vec<f32>,
        out: &mut Vec<f32>,
    ) {
        self.pass_into(src, y0, y1, Some(src), tmp, out);
    }

    /// Two passes over `src` for image rows `y0..y1`, into `out` packed from
    /// `y0`, reusing `tmp` for the horizontal results.
    fn pass_into(
        &self,
        src: &Plane<'_>,
        y0: usize,
        y1: usize,
        orig: Option<&Plane<'_>>,
        tmp: &mut Vec<f32>,
        out: &mut Vec<f32>,
    ) {
        let (w, h) = (src.w, src.h);
        let r = self.r.max(0) as usize;
        let first = y0.saturating_sub(r).max(src.base);
        let last = (y1 + r).min(h);
        let rows = last - first;
        // Every element is written below, so only the length has to change.
        tmp.resize(w * rows, 0.0);
        self.row_pass_into(src, first, tmp);
        let hpass = Plane {
            data: &tmp[..],
            w,
            h,
            base: first,
        };
        out.resize(w * (y1 - y0), 0.0);
        self.col_pass_into(&hpass, y0, orig, out);
    }
}

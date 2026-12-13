//! Spatial passes on encoded pixels: the separable Gaussian blur the rest of
//! the engine shares, and the grain-aware sharpening.
//!
//! Both walk the picture in bands of rows. A Gaussian is two passes, so a
//! band computes the horizontal results for just the rows its vertical pass
//! reaches into (the halo is recomputed), and sharpening's blurs read the
//! previous stage's bands directly instead of materialising a full-frame
//! product or channel copy per pass. Both passes walk the picture in strips
//! small enough to stay in L1, four taps at a time, so a strip's running sums
//! are loaded and stored a quarter as often while their sources stream past.
//! The arithmetic, and the order of the sums within each output, is unchanged.

use rayon::prelude::*;

use super::super::color::luma;
use super::super::presets::SharpenDef;

/// Rows of sharpening scratch the banded passes aim for, in bytes (the six
/// blurred covariances). Small enough that a band's working set stays near a
/// laptop's L2 cache; measured fastest of 2, 4 and 8 MB on an M3.
const BAND_BYTES: usize = 8 << 20;
/// Fewest rows in a sharpening band.
const BAND_MIN: usize = 16;
/// Most rows in a sharpening band.
const BAND_MAX: usize = 256;
/// Floats per strip of the horizontal and vertical taps. 2 KB keeps a strip's
/// running sums in L1 for the whole tap walk.
const STRIP: usize = 512;

/// One channel of the picture, flat: rows of `w` from image row `base`. `data`
/// may hold only part of the image, which is `h` rows tall.
struct Plane<'a> {
    data: &'a [f32],
    w: usize,
    h: usize,
    base: usize,
}

/// A normalised one-dimensional Gaussian.
struct Kernel {
    /// Taps on each side: `sigma * 3`, rounded up.
    r: isize,
    /// Tap weights from `-r` to `r`, normalised to sum 1.
    k: Vec<f32>,
}

impl Kernel {
    /// `None` when the blur would do nothing (`sigma <= 0.05`).
    fn new(sigma: f32) -> Option<Self> {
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
    fn identity() -> Self {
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
    fn col_pass_into(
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
    fn row_pass_prod_into(&self, a: &[f32], b: &[f32], w: usize, tmp: &mut Vec<f32>) {
        tmp.resize(a.len(), 0.0);
        tmp.par_chunks_mut(w).enumerate().for_each_init(
            || vec![0.0f32; w],
            |prod, (i, row)| {
                let off = i * w;
                for ((p, &x), &y) in prod.iter_mut().zip(&a[off..off + w]).zip(&b[off..off + w]) {
                    *p = x * y;
                }
                self.row_into(prod, row);
            },
        );
    }

    /// Blur of `src` for image rows `y0..y1`, into `out` packed from `y0`.
    fn blur_into(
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
    fn detail_into(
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

/// Separable Gaussian blur of a single channel.
#[cfg(test)]
pub fn gaussian_blur_1(data: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    match Kernel::new(sigma) {
        None => (0..w * h).map(|i| data[i]).collect(),
        Some(_) if w == 0 || h == 0 => Vec::new(),
        Some(k) => {
            let src = Plane {
                data,
                w,
                h,
                base: 0,
            };
            let mut tmp = Vec::new();
            let mut out = Vec::new();
            k.blur_into(&src, 0, h, &mut tmp, &mut out);
            out
        }
    }
}

/// Separable Gaussian blur of RGB data.
pub fn gaussian_blur_3(data: &[[f32; 3]], w: usize, h: usize, sigma: f32) -> Vec<[f32; 3]> {
    let Some(k) = Kernel::new(sigma) else {
        return data.to_vec();
    };
    if w == 0 || h == 0 {
        return vec![[0.0f32; 3]; data.len()];
    }
    let n = data.len();
    let mut ch = vec![0.0f32; n];
    let mut tmp = Vec::new();
    let mut blurred = Vec::new();
    let mut out = vec![[0.0f32; 3]; n];
    for c in 0..3 {
        // Unpack, blur and pack back one channel at a time, so one channel
        // and one horizontal pass live at once instead of three of each.
        ch.par_chunks_mut(w)
            .zip(data.par_chunks(w))
            .for_each(|(row, src)| {
                for (o, p) in row.iter_mut().zip(src) {
                    *o = p[c];
                }
            });
        let plane = Plane {
            data: &ch[..],
            w,
            h,
            base: 0,
        };
        k.blur_into(&plane, 0, h, &mut tmp, &mut blurred);
        out.par_chunks_mut(w)
            .zip(blurred.par_chunks(w))
            .for_each(|(row, src)| {
                for (p, &v) in row.iter_mut().zip(src) {
                    p[c] = v;
                }
            });
    }
    out
}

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
fn sharpen_banded(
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
const GRAIN_SCALE: f32 = 2.5;
/// Share of the grain band taken out where there is no edge.
const GRAIN_DAMP: f32 = 0.25;

#[cfg(test)]
mod reference {
    //! The previous implementations, kept verbatim (private to the tests) so
    //! the banded passes can be shown to produce the same bits.

    use super::*;

    /// Separable Gaussian blur of a single channel.
    pub(super) fn gaussian_blur_1(data: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
        if sigma <= 0.05 || w == 0 || h == 0 {
            return data.to_vec();
        }
        let r = (sigma * 3.0).ceil() as isize;
        let kernel: Vec<f32> = (-r..=r)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let ks: f32 = kernel.iter().sum();
        let kernel: Vec<f32> = kernel.iter().map(|v| v / ks).collect();
        let mut tmp = vec![0.0f32; w * h];
        tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let mut acc = 0.0;
                for (i, k) in kernel.iter().enumerate() {
                    let xx = (x as isize + i as isize - r).clamp(0, w as isize - 1) as usize;
                    acc += data[y * w + xx] * k;
                }
                row[x] = acc;
            }
        });
        let mut out = vec![0.0f32; w * h];
        out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let mut acc = 0.0;
                for (i, k) in kernel.iter().enumerate() {
                    let yy = (y as isize + i as isize - r).clamp(0, h as isize - 1) as usize;
                    acc += tmp[yy * w + x] * k;
                }
                row[x] = acc;
            }
        });
        out
    }

    /// Separable Gaussian blur of RGB data.
    pub(super) fn gaussian_blur_3(
        data: &[[f32; 3]],
        w: usize,
        h: usize,
        sigma: f32,
    ) -> Vec<[f32; 3]> {
        let mut out = vec![[0.0f32; 3]; data.len()];
        for c in 0..3 {
            let ch: Vec<f32> = data.iter().map(|p| p[c]).collect();
            let b = gaussian_blur_1(&ch, w, h, sigma);
            for (o, v) in out.iter_mut().zip(b) {
                o[c] = v;
            }
        }
        out
    }

    pub(super) fn sharpen(data: &mut [[f32; 3]], w: usize, h: usize, def: SharpenDef, scale: f32) {
        let radius = def.radius * scale;
        if radius < 0.35 {
            return;
        }
        let blur = |c: usize, sigma: f32| {
            let ch: Vec<f32> = data.iter().map(|p| p[c]).collect();
            gaussian_blur_1(&ch, w, h, sigma)
        };
        // Per channel: fine band (detail) and fine + middle band (for the
        // correlation, which needs the grain's scale too).
        let mut fine = Vec::with_capacity(3);
        let mut band = Vec::with_capacity(3);
        for c in 0..3 {
            let (b1, b2) = (blur(c, radius), blur(c, radius * GRAIN_SCALE));
            fine.push(
                data.iter()
                    .zip(&b1)
                    .map(|(p, b)| p[c] - b)
                    .collect::<Vec<f32>>(),
            );
            band.push(
                data.iter()
                    .zip(&b2)
                    .map(|(p, b)| p[c] - b)
                    .collect::<Vec<f32>>(),
            );
        }
        // Local (co)variances of the bands.
        let window = radius * GRAIN_SCALE;
        let local = |a: usize, b: usize| {
            let prod: Vec<f32> = band[a].iter().zip(&band[b]).map(|(x, y)| x * y).collect();
            gaussian_blur_1(&prod, w, h, window)
        };
        let (rr, gg, bb) = (local(0, 0), local(1, 1), local(2, 2));
        let (rg, gb, rb) = (local(0, 1), local(1, 2), local(0, 2));
        let th = def.threshold;
        data.par_iter_mut().enumerate().for_each(|(i, p)| {
            let corr = |xy: f32, xx: f32, yy: f32| xy / (xx * yy).sqrt().max(1e-12);
            let r =
                (corr(rg[i], rr[i], gg[i]) + corr(gb[i], gg[i], bb[i]) + corr(rb[i], rr[i], bb[i]))
                    / 3.0;
            // 0 for grain (uncorrelated) … 1 for an edge.
            let t = ((r - 0.3) / 0.5).clamp(0.0, 1.0);
            let edge = t * t * (3.0 - 2.0 * t);
            let f = [0, 1, 2].map(|c| fine[c][i]);
            let m = [0, 1, 2].map(|c| band[c][i] - fine[c][i]);
            let mut d = luma(f);
            if th > 0.0 && d.abs() < th {
                d *= d.abs() / th;
            }
            let a = def.amount * edge * d;
            for c in 0..3 {
                p[c] = (p[c] + a - GRAIN_DAMP * (1.0 - edge) * m[c]).clamp(0.0, 1.0);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(i: usize, salt: u32) -> f32 {
        let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297A_2D39);
        x ^= x >> 15;
        x as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn pixels(n: usize, seed: u32) -> Vec<[f32; 3]> {
        (0..n)
            .map(|i| {
                let v = |salt: u32| 0.5 + 0.5 * noise(i, salt ^ seed);
                [v(11), v(23), v(37)]
            })
            .collect()
    }

    fn same(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
    }

    fn same3(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()))
    }

    const SIZES: [(usize, usize); 4] = [(1, 1), (7, 3), (64, 48), (513, 257)];

    #[test]
    fn gaussian_matches_the_reference() {
        for (w, h) in SIZES {
            let data = pixels(w * h, 1);
            for sigma in [0.0, 0.049, 0.05, 0.06, 0.8, 1.3, 3.25, 12.0] {
                for c in 0..3 {
                    let ch: Vec<f32> = data.iter().map(|p| p[c]).collect();
                    assert!(
                        same(
                            &reference::gaussian_blur_1(&ch, w, h, sigma),
                            &gaussian_blur_1(&ch, w, h, sigma)
                        ),
                        "gaussian 1ch {w}x{h} sigma {sigma}"
                    );
                }
                assert!(
                    same3(
                        &reference::gaussian_blur_3(&data, w, h, sigma),
                        &gaussian_blur_3(&data, w, h, sigma)
                    ),
                    "gaussian 3ch {w}x{h} sigma {sigma}"
                );
            }
        }
    }

    fn def(amount: f32, radius: f32, threshold: f32) -> SharpenDef {
        SharpenDef {
            amount,
            radius,
            threshold,
            lr_sharpness: 100.0,
        }
    }

    fn check_sharpen(w: usize, h: usize, seed: u32, def: SharpenDef, scale: f32, bands: &[usize]) {
        let src = pixels(w * h, seed);
        let mut old = src.clone();
        reference::sharpen(&mut old, w, h, def, scale);
        let radius = def.radius * scale;
        let fine_k = Kernel::new(radius).unwrap_or_else(Kernel::identity);
        let wide_k = Kernel::new(radius * GRAIN_SCALE).unwrap_or_else(Kernel::identity);
        for &band in bands {
            let mut new = src.clone();
            if radius < 0.35 {
                sharpen(&mut new, w, h, def, scale);
            } else {
                sharpen_banded(&mut new, w, h, def, &fine_k, &wide_k, band);
            }
            assert!(
                same3(&old, &new),
                "sharpen {w}x{h} amount {} radius {} threshold {} scale {scale} band {band}",
                def.amount,
                def.radius,
                def.threshold,
            );
        }
    }

    #[test]
    fn sharpen_matches_the_reference() {
        let defs = [
            def(0.0, 1.3, 0.012),
            def(0.9, 1.3, 0.012),
            def(0.6, 1.0, 0.0),
            def(1.0, 0.34, 0.0),
            def(1.2, 4.0, 0.0),
        ];
        let scales = [1.0, 0.5, 0.2];
        for (w, h) in SIZES {
            // The big size gets a thinner slice of the matrix; the small ones
            // walk every band shape.
            let small = w * h < 100_000;
            for (seed, d) in defs.iter().enumerate() {
                if !small && seed > 1 {
                    break;
                }
                for scale in scales {
                    if !small && scale < 0.5 {
                        continue;
                    }
                    let reach = Kernel::new(d.radius * scale * GRAIN_SCALE)
                        .map_or(0, |k| k.r.max(0) as usize);
                    let auto = (BAND_BYTES / (24 * w))
                        .min(BAND_MAX)
                        .max(BAND_MIN.max(4 * reach + 16))
                        .min(h);
                    let bands = if small {
                        [auto, (2 * reach).max(1), 4 * reach + 1, h.max(1)]
                    } else {
                        [auto, (2 * reach).max(1), h.max(1), h.max(1)]
                    };
                    check_sharpen(w, h, seed as u32, *d, scale, &bands);
                }
            }
        }
    }
}

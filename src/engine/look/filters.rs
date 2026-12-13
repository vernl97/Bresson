//! Spatial passes on encoded pixels: the separable Gaussian blur the rest of
//! the engine shares, and the grain-aware sharpening.
//!
//! Both walk the picture in bands of rows. A Gaussian is two passes, so a
//! band computes the horizontal results for just the rows its vertical pass
//! reaches into (the halo is recomputed), and sharpening's blurs read the
//! previous stage's bands directly instead of materialising a full-frame
//! product or channel copy per pass. The arithmetic, and the order of the
//! sums within each output, is unchanged.

use rayon::prelude::*;

use super::super::color::luma;
use super::super::presets::SharpenDef;

/// Rows of sharpening scratch the banded passes aim for, in bytes (the six
/// blurred covariances).
const BAND_BYTES: usize = 64 << 20;
/// Fewest rows in a sharpening band.
const BAND_MIN: usize = 16;
/// Most rows in a sharpening band.
const BAND_MAX: usize = 512;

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

    /// Horizontal pass over image rows `first..first + rows`, reading the
    /// source packed from image row `base` (a flat index). Rows are returned
    /// packed from the first one.
    fn row_pass<F>(&self, w: usize, first: usize, rows: usize, base: usize, src: F) -> Vec<f32>
    where
        F: Fn(usize) -> f32 + Sync,
    {
        let mut tmp = vec![0.0f32; w * rows];
        tmp.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
            let off = (first - base + i) * w;
            for x in 0..w {
                let mut acc = 0.0;
                for (o, k) in self.k.iter().enumerate() {
                    let xx = (x as isize + o as isize - self.r).clamp(0, w as isize - 1) as usize;
                    acc += src(off + xx) * k;
                }
                row[x] = acc;
            }
        });
        tmp
    }

    /// Vertical pass for `count` image rows starting at `out`, over
    /// horizontal results packed from image row `first`.
    fn col_pass(
        &self,
        tmp: &[f32],
        w: usize,
        h: usize,
        first: usize,
        out: usize,
        count: usize,
    ) -> Vec<f32> {
        let mut rows = vec![0.0f32; w * count];
        rows.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
            let y = out + i;
            for (x, o) in row.iter_mut().enumerate() {
                let mut acc = 0.0;
                for (j, k) in self.k.iter().enumerate() {
                    let yy = (y as isize + j as isize - self.r).clamp(0, h as isize - 1) as usize;
                    acc += tmp[(yy - first) * w + x] * k;
                }
                *o = acc;
            }
        });
        rows
    }

    /// Blur of `ch`, a contiguous block of rows starting at image row
    /// `base`, for image rows `y0..y1`.
    fn blur(&self, ch: &[f32], w: usize, h: usize, base: usize, y0: usize, y1: usize) -> Vec<f32> {
        let r = self.r.max(0) as usize;
        let first = y0.saturating_sub(r).max(base);
        let last = (y1 + r).min(h);
        let tmp = self.row_pass(w, first, last - first, base, |i| ch[i]);
        self.col_pass(&tmp, w, h, first, y0, y1 - y0)
    }
}

/// Full-frame blur of a per-pixel source.
fn gaussian_blur_by<F>(w: usize, h: usize, sigma: f32, src: F) -> Vec<f32>
where
    F: Fn(usize) -> f32 + Sync,
{
    match Kernel::new(sigma) {
        None => (0..w * h).map(src).collect(),
        Some(_) if w == 0 || h == 0 => Vec::new(),
        Some(k) => {
            let tmp = k.row_pass(w, 0, h, 0, src);
            k.col_pass(&tmp, w, h, 0, 0, h)
        }
    }
}

/// Separable Gaussian blur of a single channel.
pub fn gaussian_blur_1(data: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    gaussian_blur_by(w, h, sigma, |i| data[i])
}

/// Separable Gaussian blur of RGB data.
pub fn gaussian_blur_3(data: &[[f32; 3]], w: usize, h: usize, sigma: f32) -> Vec<[f32; 3]> {
    let channels: Vec<Vec<f32>> = (0..3)
        .into_par_iter()
        .map(|c| {
            let ch: Vec<f32> = data.iter().map(|p| p[c]).collect();
            gaussian_blur_1(&ch, w, h, sigma)
        })
        .collect();
    let mut out = vec![[0.0f32; 3]; data.len()];
    for (c, ch) in channels.into_iter().enumerate() {
        for (o, v) in out.iter_mut().zip(ch) {
            o[c] = v;
        }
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
    let mut y0 = 0;
    while y0 < h {
        let y1 = (y0 + band).min(h);
        // Rows of the fine and grain bands this group needs: the wide blur
        // has the larger reach, and the covariance window shares its sigma.
        let b0 = y0.saturating_sub(reach);
        let b1 = (y1 + reach).min(h);
        let (fine, wide): (Vec<Vec<f32>>, Vec<Vec<f32>>) = {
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
            let first = b0.saturating_sub(reach);
            let last = (b1 + reach).min(h);
            (0..3)
                .into_par_iter()
                .map(|c| {
                    // One contiguous copy of the rows both blurs read, then
                    // the blurs themselves work on flat rows.
                    let mut ch = Vec::with_capacity((last - first) * w);
                    for y in first..last {
                        for x in 0..w {
                            ch.push(orig(y, x)[c]);
                        }
                    }
                    let f = fine_k.blur(&ch, w, h, first, b0, b1);
                    let g = wide_k.blur(&ch, w, h, first, b0, b1);
                    let diff = |blur: Vec<f32>| -> Vec<f32> {
                        let mut out = Vec::with_capacity(blur.len());
                        let mut i = 0;
                        for y in b0..b1 {
                            let off = (y - first) * w;
                            for x in 0..w {
                                out.push(ch[off + x] - blur[i]);
                                i += 1;
                            }
                        }
                        out
                    };
                    (diff(f), diff(g))
                })
                .unzip()
        };
        // Local (co)variances of the wide bands, over this band's output.
        let pairs = vec![(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (0, 2)];
        let cov: Vec<Vec<f32>> = pairs
            .into_par_iter()
            .map(|(a, b)| {
                // Product of the two bands, then its blur; the taps pay for
                // one contiguous row of products, not two bands.
                let prod: Vec<f32> = wide[a].iter().zip(&wide[b]).map(|(x, y)| x * y).collect();
                let tmp = wide_k.row_pass(w, b0, b1 - b0, b0, |i| prod[i]);
                wide_k.col_pass(&tmp, w, h, b0, y0, y1 - y0)
            })
            .collect();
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
                for (x, p) in row.iter_mut().enumerate() {
                    let j = l + x;
                    let k = m + x;
                    let corr = |xy: f32, xx: f32, yy: f32| xy / (xx * yy).sqrt().max(1e-12);
                    let r = (corr(cov[3][k], cov[0][k], cov[1][k])
                        + corr(cov[4][k], cov[1][k], cov[2][k])
                        + corr(cov[5][k], cov[0][k], cov[2][k]))
                        / 3.0;
                    // 0 for grain (uncorrelated) … 1 for an edge.
                    let t = ((r - 0.3) / 0.5).clamp(0.0, 1.0);
                    let edge = t * t * (3.0 - 2.0 * t);
                    let f = [0, 1, 2].map(|c| fine[c][j]);
                    let mid = [0, 1, 2].map(|c| wide[c][j] - fine[c][j]);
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

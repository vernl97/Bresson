use super::gaussian::{gaussian_blur_1, gaussian_blur_3};
use super::kernel::Kernel;
use super::sharpen::{BAND_BYTES, BAND_MAX, BAND_MIN, GRAIN_SCALE, sharpen, sharpen_banded};
use crate::engine::presets::SharpenDef;

mod reference {
    //! The previous implementations, kept verbatim (private to the tests) so
    //! the banded passes can be shown to produce the same bits.

    use rayon::prelude::*;

    use super::super::sharpen::{GRAIN_DAMP, GRAIN_SCALE};
    use crate::engine::color::luma;
    use crate::engine::presets::SharpenDef;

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
                let reach =
                    Kernel::new(d.radius * scale * GRAIN_SCALE).map_or(0, |k| k.r.max(0) as usize);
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

//! Separable Gaussian blur entry points, built on the shared kernel.

use rayon::prelude::*;

use super::kernel::{Kernel, Plane};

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

//! Flat-field correction: divides out uneven illumination and lens falloff,
//! measured from a frame of the bare light source (or of clear film leader)
//! shot with the same camera, lens and light as the negatives.
//!
//! Uneven light is a multiplicative, spatially varying factor on the scan.
//! In density it becomes an offset that changes across the frame, which the
//! per-channel levels cannot absorb: corners go denser and change colour.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::Result;

use super::decode::{self, SourceImage};
use super::look;

/// Long edge of the stored gain map; illumination varies slowly.
const MAP_SIZE: usize = 64;

/// Per-channel gain map, 1 in the centre of the frame.
pub struct FlatField {
    w: usize,
    h: usize,
    gain: Vec<[f32; 3]>,
}

impl FlatField {
    /// Build from a flat frame: smoothed, then each channel normalised to
    /// the mean of the central tenth of the frame.
    fn from_source(src: &SourceImage) -> Self {
        let (d, w, h) = decode::downscale(&src.data, src.width, src.height, 4 * MAP_SIZE);
        let d = look::gaussian_blur_3(&d, w, h, 6.0);
        let (d, w, h) = decode::downscale(&d, w, h, MAP_SIZE);
        let (cx, cy) = (w / 2, h / 2);
        let (rx, ry) = ((w / 10).max(1), (h / 10).max(1));
        let mut centre = [0.0f64; 3];
        let mut n = 0.0;
        for y in cy.saturating_sub(ry)..(cy + ry).min(h) {
            for x in cx.saturating_sub(rx)..(cx + rx).min(w) {
                for c in 0..3 {
                    centre[c] += d[y * w + x][c] as f64;
                }
                n += 1.0;
            }
        }
        let centre = centre.map(|v| (v / n) as f32);
        let gain = d
            .iter()
            .map(|p| std::array::from_fn(|c| centre[c] / p[c].max(centre[c] * 0.05)))
            .collect();
        Self { w, h, gain }
    }

    pub fn load(path: &Path) -> Result<Self> {
        Ok(Self::from_source(&decode::load(path, Some(4 * MAP_SIZE))?))
    }

    /// Gain at normalised coordinates (0..1), bilinear.
    ///
    /// The reference [`Self::apply`] reproduces per pixel.
    #[cfg(test)]
    pub fn at(&self, u: f32, v: f32) -> [f32; 3] {
        let x = (u * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let y = (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let g = |x: usize, y: usize| self.gain[y * self.w + x];
        let (a, b, c, d) = (g(x0, y0), g(x1, y0), g(x0, y1), g(x1, y1));
        std::array::from_fn(|k| {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            top + (bottom - top) * ty
        })
    }

    /// Apply to a source-sized buffer.
    pub fn apply(&self, data: &[[f32; 3]], w: usize, h: usize) -> Vec<[f32; 3]> {
        let expected = w
            .checked_mul(h)
            .expect("FlatField::apply: width * height overflows usize");
        assert_eq!(
            data.len(),
            expected,
            "FlatField::apply: {}x{} buffer needs {expected} pixels, got {}",
            w,
            h,
            data.len()
        );
        if w == 0 || h == 0 || self.w == 0 || self.h == 0 {
            return data.to_vec();
        }
        use rayon::prelude::*;
        // The column part of the bilinear lookup is the same for every row:
        // work out each column's neighbours and weight once.
        let cols: Vec<(usize, usize, f32)> = (0..w)
            .map(|x| {
                let u = (x as f32 + 0.5) / w as f32;
                let gx = (u * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
                let x0 = gx as usize;
                (x0, (x0 + 1).min(self.w - 1), gx - x0 as f32)
            })
            .collect();
        // Horizontal interpolation depends only on the gain-map row and the
        // output column, not on the output row: precompute it once per map
        // row, then each output pixel is two loads and one vertical lerp
        // instead of four loads and three lerps. Same arithmetic order as
        // the direct bilinear lookup, bit for bit.
        let mut hrows = vec![[0.0f32; 3]; self.h * w];
        for (gy, dst) in hrows.chunks_mut(w).enumerate() {
            let row = &self.gain[gy * self.w..gy * self.w + self.w];
            for (x, o) in dst.iter_mut().enumerate() {
                let (x0, x1, tx) = cols[x];
                *o = std::array::from_fn(|k| row[x0][k] + (row[x1][k] - row[x0][k]) * tx);
            }
        }
        let mut out = vec![[0.0f32; 3]; data.len()];
        out.par_chunks_mut(w)
            .zip(data.par_chunks(w))
            .enumerate()
            .for_each(|(y, (dst, src))| {
                let v = (y as f32 + 0.5) / h as f32;
                let gy = (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
                let (y0, ty) = {
                    let y0 = gy as usize;
                    (y0, gy - y0 as f32)
                };
                let y1 = (y0 + 1).min(self.h - 1);
                let row0 = &hrows[y0 * w..y0 * w + w];
                let row1 = &hrows[y1 * w..y1 * w + w];
                for (x, (o, p)) in dst.iter_mut().zip(src).enumerate() {
                    let g = |k: usize| {
                        let (top, bottom) = (row0[x][k], row1[x][k]);
                        top + (bottom - top) * ty
                    };
                    *o = [p[0] * g(0), p[1] * g(1), p[2] * g(2)];
                }
            });
        out
    }
}

/// The flat field at `path`, loaded once.
pub fn get(path: &Path) -> Option<Arc<FlatField>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<FlatField>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut c = cache.lock().ok()?;
    c.entry(path.to_path_buf())
        .or_insert_with(|| match FlatField::load(path) {
            Ok(f) => Some(Arc::new(f)),
            Err(e) => {
                eprintln!("flat field {}: {e:#}", path.display());
                None
            }
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row-wise, precomputed-column fast path divides out the same gain
    /// as the per-pixel bilinear [`FlatField::at`].
    #[test]
    fn apply_matches_the_bilinear_lookup() {
        let (gw, gh) = (7usize, 5usize);
        let gain: Vec<[f32; 3]> = (0..gw * gh)
            .map(|i| {
                let t = i as f32 * 0.01;
                [0.9 + t, 1.0, 1.1 - t]
            })
            .collect();
        let f = FlatField { w: gw, h: gh, gain };
        for (w, h) in [(23usize, 17usize), (1, 1), (640, 3)] {
            let data: Vec<[f32; 3]> = (0..w * h)
                .map(|i| [(i % 11) as f32 * 0.1, 0.5, 1.0])
                .collect();
            let out = f.apply(&data, w, h);
            assert_eq!(out.len(), data.len(), "{w}×{h}");
            for y in 0..h {
                for x in 0..w {
                    let g = f.at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                    let p = data[y * w + x];
                    for c in 0..3 {
                        let want = p[c] * g[c];
                        let got = out[y * w + x][c];
                        assert!((got - want).abs() < 1e-6, "{w}×{h} at {x},{y}");
                    }
                }
            }
        }
    }

    fn unit_flat() -> FlatField {
        FlatField {
            w: 1,
            h: 1,
            gain: vec![[1.0; 3]],
        }
    }

    #[test]
    #[should_panic(expected = "FlatField::apply")]
    fn apply_rejects_mismatched_buffer() {
        let _ = unit_flat().apply(&[[0.0; 3]; 3], 2, 2);
    }

    #[test]
    #[should_panic(expected = "FlatField::apply")]
    fn apply_rejects_nonempty_buffer_for_zero_size() {
        let _ = unit_flat().apply(&[[0.0; 3]], 0, 5);
    }

    #[test]
    #[should_panic(expected = "overflows")]
    fn apply_rejects_overflowing_dimensions() {
        let _ = unit_flat().apply(&[], usize::MAX, 2);
    }

    #[test]
    fn apply_accepts_zero_size_edges() {
        let empty = FlatField {
            w: 0,
            h: 0,
            gain: Vec::new(),
        };
        assert!(empty.apply(&[], 0, 0).is_empty());
        assert!(empty.apply(&[], 0, 5).is_empty());
        assert!(unit_flat().apply(&[], 4, 0).is_empty());
    }
}

//! Bayer demosaicing for full-resolution exports: a ratio-corrected
//! directional method after Luis Sanz Rodríguez's RCD (as used by
//! RawTherapee and darktable).
//!
//! 1. The interpolation direction per pixel comes from local vertical and
//!    horizontal activity, refined against its neighbours.
//! 2. Green at red and blue sites is estimated from each neighbouring green
//!    scaled by the low-pass ratio between the two positions (which keeps
//!    colour edges from bleeding), weighted by directional gradients.
//! 3. Red and blue are rebuilt from colour differences to green: along the
//!    diagonals at blue / red sites, along the cardinals at green sites.
//!
//! The four-pixel border falls back to averaging the same colour nearby.
//!
//! The pass is tiled for cache residency: bands of [`TILE_H`] output rows are
//! processed [`TILE_W`] columns at a time with a [`HALO`]-pixel read margin,
//! each stage working on the padded tile in a per-thread scratch buffer. Every
//! stage only fills the sub-rectangle that the next stage reads, one stage's
//! stencil out at a time. The result is bit-identical to the whole-frame
//! formulation (see `tiled_rcd_matches_reference`).

use rayon::prelude::*;

use tile::{ScratchGuard, demosaic_tile};

mod passes;
mod tile;

const EPS: f32 = 1e-5;
const BORDER: usize = 4;

/// Output rows per tile band.
const TILE_H: usize = 96;
/// Output columns per tile.
const TILE_W: usize = 256;
/// Read margin around a tile: the exact reach of the five stages (stage 5
/// reads 3 pixels out, stage 4 another 2 and stage 3 another 4 - 9 in all).
const HALO: usize = 9;

/// Scratch length of the largest padded tile.
const MAX_N: usize = (TILE_W + 2 * HALO) * (TILE_H + 2 * HALO);

/// A half-open box in padded-tile coordinates.
#[derive(Clone, Copy)]
struct Rect {
    y0: usize,
    y1: usize,
    x0: usize,
    x1: usize,
}

impl Rect {
    /// Grow by `m` pixels, staying `margin` pixels clear of the padded tile's
    /// edge (a stage's own stencil needs an interior margin there).
    fn grown(self, m: usize, margin: usize, tw: usize, th: usize) -> Self {
        Self {
            y0: self.y0.saturating_sub(m).max(margin),
            y1: (self.y1 + m).min(th.saturating_sub(margin)),
            x0: self.x0.saturating_sub(m).max(margin),
            x1: (self.x1 + m).min(tw.saturating_sub(margin)),
        }
    }
}

/// Demosaic `m` (`w` × `h`, one sample per pixel) where `color(row, col)`
/// gives each site's colour: 0 red, 1 green, 2 blue.
pub fn rcd(
    m: &[f32],
    w: usize,
    h: usize,
    color: impl Fn(usize, usize) -> usize + Sync,
) -> Vec<[f32; 3]> {
    if w < 2 * BORDER + 2 || h < 2 * BORDER + 2 {
        let col: Vec<u8> = (0..w * h).map(|i| color(i / w, i % w) as u8).collect();
        return average_fill(m, w, h, &col, 0);
    }
    // A Bayer mosaic repeats every 2×2, so probing one cell describes the
    // site colour of every pixel without a full-frame colour plane.
    let pat = [
        [color(0, 0) as u8, color(0, 1) as u8],
        [color(1, 0) as u8, color(1, 1) as u8],
    ];

    let mut rgb = vec![[0.0f32; 3]; w * h];
    rgb.par_chunks_mut(TILE_H * w).enumerate().for_each_init(
        ScratchGuard::take,
        |sc, (by, band_out)| {
            let y0 = by * TILE_H;
            let y1 = (y0 + TILE_H).min(h);
            let mut x0 = 0;
            while x0 < w {
                let x1 = (x0 + TILE_W).min(w);
                demosaic_tile(m, w, h, pat, x0, y0, x1, y1, band_out, sc);
                x0 = x1;
            }
        },
    );
    rgb
}

/// Each pixel's own sample plus 5×5 same-colour averages of the others;
/// only computed outside an inner margin of `skip` pixels (0: everywhere).
fn average_fill(m: &[f32], w: usize, h: usize, col: &[u8], skip: usize) -> Vec<[f32; 3]> {
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (r, c) = (i / w, i % w);
            if skip > 0 && r >= skip && r < h - skip && c >= skip && c < w - skip {
                return [0.0; 3];
            }
            let (mut sum, mut cnt) = ([0.0f32; 3], [0u32; 3]);
            for y in r.saturating_sub(2)..(r + 3).min(h) {
                for x in c.saturating_sub(2)..(c + 3).min(w) {
                    let j = y * w + x;
                    sum[col[j] as usize] += m[j];
                    cnt[col[j] as usize] += 1;
                }
            }
            let mut p: [f32; 3] = std::array::from_fn(|k| sum[k] / cnt[k].max(1) as f32);
            p[col[i] as usize] = m[i];
            p
        })
        .collect()
}

/// The border value of one image pixel: its own sample and the 5×5
/// same-colour averages of the others.
fn border_pixel(m: &[f32], w: usize, h: usize, pat: [[u8; 2]; 2], r: usize, c: usize) -> [f32; 3] {
    let (mut sum, mut cnt) = ([0.0f32; 3], [0u32; 3]);
    for y in r.saturating_sub(2)..(r + 3).min(h) {
        for x in c.saturating_sub(2)..(c + 3).min(w) {
            let j = y * w + x;
            let k = pat[y & 1][x & 1] as usize;
            sum[k] += m[j];
            cnt[k] += 1;
        }
    }
    let mut p: [f32; 3] = std::array::from_fn(|k| sum[k] / cnt[k].max(1) as f32);
    p[pat[r & 1][c & 1] as usize] = m[r * w + c];
    p
}

#[cfg(test)]
mod tests;

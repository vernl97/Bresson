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

/// Per-thread working set for one padded tile; reused across tiles.
struct TileScratch {
    m: Vec<f32>,
    act_a: Vec<f32>,
    act_b: Vec<f32>,
    vh: Vec<f32>,
    pq: Vec<f32>,
    lpf: Vec<f32>,
    green: Vec<f32>,
    red: Vec<f32>,
    blue: Vec<f32>,
}

impl TileScratch {
    fn new() -> Self {
        Self {
            m: vec![0.0; MAX_N],
            act_a: vec![0.0; MAX_N],
            act_b: vec![0.0; MAX_N],
            vh: vec![0.0; MAX_N],
            pq: vec![0.0; MAX_N],
            lpf: vec![0.0; MAX_N],
            green: vec![0.0; MAX_N],
            red: vec![0.0; MAX_N],
            blue: vec![0.0; MAX_N],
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
        TileScratch::new,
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

/// Run all five stages over one padded tile, writing its `x0..x1` × `y0..y1`
/// output block into `band_out` (which starts at row `y0`).
#[allow(clippy::too_many_arguments)]
fn demosaic_tile(
    m: &[f32],
    w: usize,
    h: usize,
    pat: [[u8; 2]; 2],
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    band_out: &mut [[f32; 3]],
    sc: &mut TileScratch,
) {
    let py0 = y0.saturating_sub(HALO);
    let py1 = (y1 + HALO).min(h);
    let px0 = x0.saturating_sub(HALO);
    let px1 = (x1 + HALO).min(w);
    let tw = px1 - px0;
    let th = py1 - py0;
    let tn = tw * th;
    debug_assert!(tn <= MAX_N);
    let twi = tw as isize;
    // Column parity of the tile's left edge; turns a local column parity into
    // the image-wide one used by `pat`.
    let px_par = px0 & 1;
    // The tile's output block; each stage fills a grown copy of it.
    let out = Rect {
        y0: y0 - py0,
        y1: y1 - py0,
        x0: x0 - px0,
        x1: x1 - px0,
    };

    for (tr, dst) in sc.m[..tn].chunks_mut(tw).enumerate() {
        let src = (py0 + tr) * w + px0;
        dst.copy_from_slice(&m[src..src + tw]);
    }

    // 1. Direction: vertical vs horizontal activity, 3×3 box-summed. Green
    //    reads `vh` one pixel diagonally outside its own 5-pixel box.
    let act_box = out.grown(7, 2, tw, th);
    let vh_box = out.grown(6, 3, tw, th);
    fill_ratio(
        &sc.m[..tn],
        tw,
        twi,
        1,
        &mut sc.act_a[..tn],
        &mut sc.act_b[..tn],
        &mut sc.vh[..tn],
        act_box,
        vh_box,
    );

    // 2. Low-pass (luminance-like) image of the mosaic.
    let lpf_box = out.grown(7, 1, tw, th);
    tile_lpf(&sc.m[..tn], tw, &mut sc.lpf[..tn], lpf_box);

    // 3. Green at red / blue sites, over the margin stage 4 reads.
    let green_box = out.grown(5, 0, tw, th);
    for tr in green_box.y0..green_box.y1 {
        let gr = py0 + tr;
        let row = tr * tw;
        // Local column parity of the non-green sites on this row (each Bayer
        // row alternates between green and one colour).
        let ngp = usize::from(pat[gr & 1][px_par] == 1);
        let border_row = gr < BORDER || gr >= h - BORDER;
        // Green sites keep their own sample everywhere.
        let mut tc = first_with_parity(green_box.x0, ngp ^ 1);
        while tc < green_box.x1 {
            sc.green[row + tc] = sc.m[row + tc];
            tc += 2;
        }
        // Image border sites are averaged like the whole border; interior
        // ones use the directional ratio estimate.
        let mut tc = first_with_parity(green_box.x0, ngp);
        while tc < green_box.x1 {
            let gc = px0 + tc;
            let idx = row + tc;
            sc.green[idx] = if border_row || gc < BORDER || gc >= w - BORDER {
                border_pixel(m, w, h, pat, gr, gc)[1]
            } else {
                green_at(&sc.m[..tn], &sc.lpf[..tn], &sc.vh[..tn], tw, idx)
            };
            tc += 2;
        }
    }

    // 4. Blue at red sites and red at blue sites, along the diagonals.
    let dact_box = out.grown(5, 2, tw, th);
    let pq_box = out.grown(4, 3, tw, th);
    fill_ratio(
        &sc.m[..tn],
        tw,
        twi + 1,
        twi - 1,
        &mut sc.act_a[..tn],
        &mut sc.act_b[..tn],
        &mut sc.pq[..tn],
        dact_box,
        pq_box,
    );
    // Only rows and columns that stage 5 will read need red / blue.
    let rb_box = out.grown(3, 0, tw, th);
    for tr in rb_box.y0..rb_box.y1 {
        let gr = py0 + tr;
        let row = tr * tw;
        let ngp = usize::from(pat[gr & 1][px_par] == 1);
        let border_row = gr < BORDER || gr >= h - BORDER;
        let mut tc = first_with_parity(rb_box.x0, ngp);
        while tc < rb_box.x1 {
            let gc = px0 + tc;
            let idx = row + tc;
            if border_row || gc < BORDER || gc >= w - BORDER {
                let bp = border_pixel(m, w, h, pat, gr, gc);
                sc.red[idx] = bp[0];
                sc.blue[idx] = bp[2];
            } else if pat[gr & 1][gc & 1] == 0 {
                sc.red[idx] = sc.m[idx];
                sc.blue[idx] = diag_at(&sc.m[..tn], &sc.green[..tn], &sc.pq[..tn], tw, idx);
            } else {
                sc.blue[idx] = sc.m[idx];
                sc.red[idx] = diag_at(&sc.m[..tn], &sc.green[..tn], &sc.pq[..tn], tw, idx);
            }
            tc += 2;
        }
    }

    // 5. Red and blue at green sites, along the cardinals (every cardinal
    //    neighbour of a green site now has all three colours).
    for gr in y0..y1 {
        let tr = gr - py0;
        let row = tr * tw;
        let orow = (gr - y0) * w;
        let out_row = &mut band_out[orow + x0..orow + x1];
        if gr < BORDER || gr >= h - BORDER {
            for (o, gc) in out_row.iter_mut().zip(x0..x1) {
                *o = border_pixel(m, w, h, pat, gr, gc);
            }
            continue;
        }
        // Image-wide column parity of this row's green sites.
        let gpar = usize::from(pat[gr & 1][0] != 1);
        // Non-green sites already have all three colours.
        let mut gc = first_with_parity(x0, gpar ^ 1);
        while gc < x1 {
            let o = &mut out_row[gc - x0];
            *o = if gc < BORDER || gc >= w - BORDER {
                border_pixel(m, w, h, pat, gr, gc)
            } else {
                let idx = row + gc - px0;
                [sc.red[idx], sc.green[idx], sc.blue[idx]]
            };
            gc += 2;
        }
        // Green sites interpolate the other two from the cardinals.
        let mut gc = first_with_parity(x0, gpar);
        while gc < x1 {
            let o = &mut out_row[gc - x0];
            *o = if gc < BORDER || gc >= w - BORDER {
                border_pixel(m, w, h, pat, gr, gc)
            } else {
                let idx = row + gc - px0;
                let k = refined(&sc.vh[..tn], tw, idx);
                let r_val = cardinal_at(&sc.green[..tn], &sc.red[..tn], k, tw, idx);
                let b_val = cardinal_at(&sc.green[..tn], &sc.blue[..tn], k, tw, idx);
                [r_val, sc.green[idx], b_val]
            };
            gc += 2;
        }
    }
}

/// Local column index at or after `from` with the given parity.
fn first_with_parity(from: usize, par: usize) -> usize {
    if from & 1 == par { from } else { from + 1 }
}

/// Direction per pixel: 3×3-box-summed activity along step `d` with the other
/// axis' activity as the denominator.
#[allow(clippy::too_many_arguments)]
fn fill_ratio(
    mt: &[f32],
    tw: usize,
    da: isize,
    db: isize,
    act_a: &mut [f32],
    act_b: &mut [f32],
    out: &mut [f32],
    act: Rect,
    dst: Rect,
) {
    tile_activity(mt, tw, da, act_a, act);
    tile_activity(mt, tw, db, act_b, act);
    tile_ratio(act_a, act_b, tw, out, dst);
}

/// One axis' activity over `r`: first and second differences along step `d`.
/// The row slices are contiguous and of exactly the read length, so the loop
/// carries no bounds checks and vectorizes.
fn tile_activity(mt: &[f32], tw: usize, d: isize, out: &mut [f32], r: Rect) {
    let d = d.unsigned_abs();
    let (d2, d3, d4) = (2 * d, 3 * d, 4 * d);
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let start = base - 2 * d;
        let s = &mt[start..][..len + d4];
        let dst = &mut out[base..][..len];
        for i in 0..len {
            dst[i] = (s[i + d] - s[i + d3]).abs() + (2.0 * s[i + d2] - s[i] - s[i + d4]).abs();
        }
    }
}

/// Box-sum both activities and take their ratio over `r`.
fn tile_ratio(a: &[f32], b: &[f32], tw: usize, out: &mut [f32], r: Rect) {
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let start = base - tw - 1;
        let (a0, a1, a2) = (
            &a[start..][..len + 2],
            &a[start + tw..][..len + 2],
            &a[start + 2 * tw..][..len + 2],
        );
        let (b0, b1, b2) = (
            &b[start..][..len + 2],
            &b[start + tw..][..len + 2],
            &b[start + 2 * tw..][..len + 2],
        );
        let dst = &mut out[base..][..len];
        // The nine terms are summed in the whole-frame order, left to right, so
        // the result matches it bit for bit.
        for i in 0..len {
            let sa = a0[i]
                + a0[i + 1]
                + a0[i + 2]
                + a1[i]
                + a1[i + 1]
                + a1[i + 2]
                + a2[i]
                + a2[i + 1]
                + a2[i + 2];
            let sb = b0[i]
                + b0[i + 1]
                + b0[i + 2]
                + b1[i]
                + b1[i + 1]
                + b1[i + 2]
                + b2[i]
                + b2[i + 1]
                + b2[i + 2];
            dst[i] = sa / (sa + sb + EPS);
        }
    }
}

/// Low-pass (luminance-like) image of the tile's mosaic samples over `r`.
fn tile_lpf(mt: &[f32], tw: usize, out: &mut [f32], r: Rect) {
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let start = base - tw - 1;
        let (m0, m1, m2) = (
            &mt[start..][..len + 2],
            &mt[start + tw..][..len + 2],
            &mt[start + 2 * tw..][..len + 2],
        );
        let dst = &mut out[base..][..len];
        for i in 0..len {
            dst[i] = 0.25 * m1[i + 1]
                + 0.125 * (m1[i] + m1[i + 2] + m0[i + 1] + m2[i + 1])
                + 0.0625 * (m0[i] + m0[i + 2] + m2[i] + m2[i + 2]);
        }
    }
}

/// The padded tile's sample at `i`.
///
/// Only called for sites at least [`BORDER`] pixels inside the padded tile:
/// every caller checks that the pixel is inside the frame's own border, and the
/// stages' furthest reach (four pixels) then stays within the tile.
#[inline(always)]
fn tile_at(t: &[f32], i: usize) -> f32 {
    debug_assert!(i < t.len(), "{i} outside {}", t.len());
    // SAFETY: the padded tile extends at least `HALO` = 9 pixels past the
    // output block, and `i` is frame-interior, so `i` is inside the tile.
    unsafe { *t.get_unchecked(i) }
}

/// Direction refined against the four diagonal neighbours (NW first).
#[inline(always)]
fn refined(dir: &[f32], tw: usize, idx: usize) -> f32 {
    let nb = (tile_at(dir, idx - tw - 1)
        + tile_at(dir, idx - tw + 1)
        + tile_at(dir, idx + tw - 1)
        + tile_at(dir, idx + tw + 1))
        / 4.0;
    if (0.5 - tile_at(dir, idx)).abs() < (0.5 - nb).abs() {
        nb
    } else {
        tile_at(dir, idx)
    }
}

/// Green at a red / blue site from the two axes, weighted by `vh`.
#[inline(always)]
fn green_at(mt: &[f32], lpf: &[f32], vh: &[f32], tw: usize, idx: usize) -> f32 {
    // `back` samples `-d` (and the second / third / fourth sample beyond it).
    let est = |d: usize, back: bool| {
        let (near, far, twice, thrice, four) = if back {
            (idx - d, idx + d, idx - 2 * d, idx - 3 * d, idx - 4 * d)
        } else {
            (idx + d, idx - d, idx + 2 * d, idx + 3 * d, idx + 4 * d)
        };
        let md = tile_at(mt, near);
        let grad = EPS
            + (md - tile_at(mt, far)).abs()
            + (tile_at(mt, idx) - tile_at(mt, twice)).abs()
            + (md - tile_at(mt, thrice)).abs()
            + (tile_at(mt, twice) - tile_at(mt, four)).abs();
        let centre = tile_at(lpf, idx);
        let val = md * 2.0 * centre / (EPS + centre + tile_at(lpf, twice));
        (val, grad)
    };
    let pair = |d: usize| {
        let (a, ga) = est(d, true);
        let (b, gb) = est(d, false);
        (gb * a + ga * b) / (ga + gb)
    };
    let k = refined(vh, tw, idx);
    (k * pair(1) + (1.0 - k) * pair(tw)).max(0.0)
}

/// The opposite colour at a red / blue site from the diagonals, weighted by
/// `pq`.
#[inline(always)]
fn diag_at(mt: &[f32], green: &[f32], pq: &[f32], tw: usize, idx: usize) -> f32 {
    let est = |d: usize, back: bool| {
        let (j, far, k3, g2) = if back {
            (idx - d, idx + d, idx - 3 * d, idx - 2 * d)
        } else {
            (idx + d, idx - d, idx + 3 * d, idx + 2 * d)
        };
        let md = tile_at(mt, j);
        let grad = EPS
            + (md - tile_at(mt, far)).abs()
            + (md - tile_at(mt, k3)).abs()
            + (tile_at(green, idx) - tile_at(green, g2)).abs()
            + (tile_at(green, j) - tile_at(green, far)).abs();
        (md - tile_at(green, j), grad)
    };
    let pair = |d: usize| {
        let (a, ga) = est(d, true);
        let (b, gb) = est(d, false);
        (gb * a + ga * b) / (ga + gb)
    };
    let k = refined(pq, tw, idx);
    (tile_at(green, idx) + k * pair(tw - 1) + (1.0 - k) * pair(tw + 1)).max(0.0)
}

/// One colour at a green site from the cardinals, weighted by the already
/// refined `k` of `vh`.
#[inline(always)]
fn cardinal_at(green: &[f32], done: &[f32], k: f32, tw: usize, idx: usize) -> f32 {
    let est = |d: usize, back: bool| {
        let (j, far, k3, g2) = if back {
            (idx - d, idx + d, idx - 3 * d, idx - 2 * d)
        } else {
            (idx + d, idx - d, idx + 3 * d, idx + 2 * d)
        };
        let grad = EPS
            + (tile_at(green, idx) - tile_at(green, g2)).abs()
            + (tile_at(done, j) - tile_at(done, far)).abs()
            + (tile_at(done, j) - tile_at(done, k3)).abs();
        (tile_at(done, j) - tile_at(green, j), grad)
    };
    let pair = |d: usize| {
        let (a, ga) = est(d, true);
        let (b, gb) = est(d, false);
        (gb * a + ga * b) / (ga + gb)
    };
    (tile_at(green, idx) + k * pair(1) + (1.0 - k) * pair(tw)).max(0.0)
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
mod tests {
    use super::*;

    /// RGGB colour of a site.
    fn rggb(r: usize, c: usize) -> usize {
        match (r % 2, c % 2) {
            (0, 0) => 0,
            (1, 1) => 2,
            _ => 1,
        }
    }

    /// A test scene: a colour gradient, sharp coloured and neutral edges,
    /// and a fine grating (the hard case for demosaicing).
    fn scene(w: usize, h: usize) -> Vec<[f32; 3]> {
        (0..w * h)
            .map(|i| {
                let (y, x) = ((i / w) as f32, (i % w) as f32);
                let (fx, fy) = (x / w as f32, y / h as f32);
                if fy < 0.33 {
                    [0.2 + 0.6 * fx, 0.3 + 0.4 * fy, 0.7 - 0.5 * fx]
                } else if fy < 0.66 {
                    // Neutral and coloured squares with hard edges.
                    let tile = ((x / 12.0) as usize + (y / 12.0) as usize) % 4;
                    [
                        [0.8, 0.8, 0.8],
                        [0.1, 0.1, 0.1],
                        [0.7, 0.2, 0.1],
                        [0.1, 0.3, 0.7],
                    ][tile]
                } else {
                    // Grating: neutral stripes getting finer to the right.
                    let f = 0.05 + 0.3 * fx;
                    let v = 0.5 + 0.4 * (x * f * std::f32::consts::TAU).sin();
                    [v, v, v]
                }
            })
            .collect()
    }

    fn mosaic(img: &[[f32; 3]], w: usize) -> Vec<f32> {
        img.iter()
            .enumerate()
            .map(|(i, p)| p[rggb(i / w, i % w)])
            .collect()
    }

    /// PSNR (dB) and false colour on neutral areas (mean chroma, 0..1), over
    /// the interior.
    fn quality(out: &[[f32; 3]], truth: &[[f32; 3]], w: usize, h: usize) -> (f64, f64) {
        let (mut se, mut n, mut fc, mut nf) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for y in 8..h - 8 {
            for x in 8..w - 8 {
                let i = y * w + x;
                for c in 0..3 {
                    se += ((out[i][c] - truth[i][c]) as f64).powi(2);
                    n += 1.0;
                }
                let t = truth[i];
                if (t[0] - t[1]).abs() < 1e-6 && (t[1] - t[2]).abs() < 1e-6 {
                    let o = out[i];
                    fc += (o.iter().fold(f32::MIN, |a, &b| a.max(b))
                        - o.iter().fold(f32::MAX, |a, &b| a.min(b)))
                        as f64;
                    nf += 1.0;
                }
            }
        }
        (10.0 * (1.0 / (se / n)).log10(), fc / nf)
    }

    /// The whole-frame formulation the tiled pass must reproduce exactly.
    fn rcd_reference(
        m: &[f32],
        w: usize,
        h: usize,
        color: impl Fn(usize, usize) -> usize + Sync,
    ) -> Vec<[f32; 3]> {
        let n = w * h;
        let col: Vec<u8> = (0..n).map(|i| color(i / w, i % w) as u8).collect();
        if w < 2 * BORDER + 2 || h < 2 * BORDER + 2 {
            return average_fill(m, w, h, &col, 0);
        }
        let wi = w as isize;
        let at = |i: usize, d: isize| m[(i as isize + d) as usize];
        let interior = |i: usize, b: usize| {
            let (r, c) = (i / w, i % w);
            r >= b && r < h - b && c >= b && c < w - b
        };

        let activity = |d: isize| -> Vec<f32> {
            (0..n)
                .into_par_iter()
                .map(|i| {
                    if !interior(i, 2) {
                        return 0.0;
                    }
                    (at(i, -d) - at(i, d)).abs() + (2.0 * m[i] - at(i, -2 * d) - at(i, 2 * d)).abs()
                })
                .collect()
        };
        let ratio = |a: &[f32], b: &[f32]| -> Vec<f32> {
            (0..n)
                .into_par_iter()
                .map(|i| {
                    if !interior(i, 3) {
                        return 0.5;
                    }
                    let (mut sa, mut sb) = (0.0, 0.0);
                    for dy in -1..=1isize {
                        for dx in -1..=1isize {
                            let j = (i as isize + dy * wi + dx) as usize;
                            sa += a[j];
                            sb += b[j];
                        }
                    }
                    sa / (sa + sb + EPS)
                })
                .collect()
        };
        let vh = ratio(&activity(wi), &activity(1));
        // Prefer the neighbours' direction when it is more decided.
        let refined = |dir: &[f32], i: usize| {
            let nb = (dir[i - w - 1] + dir[i - w + 1] + dir[i + w - 1] + dir[i + w + 1]) / 4.0;
            if (0.5 - dir[i]).abs() < (0.5 - nb).abs() {
                nb
            } else {
                dir[i]
            }
        };

        let lpf: Vec<f32> = (0..n)
            .into_par_iter()
            .map(|i| {
                if !interior(i, 1) {
                    return m[i];
                }
                0.25 * m[i]
                    + 0.125 * (at(i, -1) + at(i, 1) + at(i, -wi) + at(i, wi))
                    + 0.0625 * (at(i, -wi - 1) + at(i, -wi + 1) + at(i, wi - 1) + at(i, wi + 1))
            })
            .collect();

        let border = average_fill(m, w, h, &col, BORDER);

        let green: Vec<f32> = (0..n)
            .into_par_iter()
            .map(|i| {
                if col[i] == 1 {
                    return m[i];
                }
                if !interior(i, BORDER) {
                    return border[i][1];
                }
                let est = |d: isize| {
                    let grad = EPS
                        + (at(i, d) - at(i, -d)).abs()
                        + (m[i] - at(i, 2 * d)).abs()
                        + (at(i, d) - at(i, 3 * d)).abs()
                        + (at(i, 2 * d) - at(i, 4 * d)).abs();
                    let val = at(i, d) * 2.0 * lpf[i]
                        / (EPS + lpf[i] + lpf[(i as isize + 2 * d) as usize]);
                    (val, grad)
                };
                let pair = |d: isize| {
                    let ((a, ga), (b, gb)) = (est(-d), est(d));
                    (gb * a + ga * b) / (ga + gb)
                };
                let k = refined(&vh, i);
                (k * pair(1) + (1.0 - k) * pair(wi)).max(0.0)
            })
            .collect();

        let pq = ratio(&activity(wi + 1), &activity(wi - 1));
        let mut rgb: Vec<[f32; 3]> = (0..n)
            .into_par_iter()
            .map(|i| {
                if !interior(i, BORDER) {
                    return border[i];
                }
                let mut p = [0.0f32; 3];
                p[1] = green[i];
                let c = col[i] as usize;
                p[c] = m[i];
                if c != 1 {
                    let x = 2 - c;
                    let est = |d: isize| {
                        let j = (i as isize + d) as usize;
                        let k = (i as isize - d) as usize;
                        let grad = EPS
                            + (at(i, d) - at(i, -d)).abs()
                            + (at(i, d) - at(i, 3 * d)).abs()
                            + (green[i] - green[(i as isize + 2 * d) as usize]).abs()
                            + (green[j] - green[k]).abs();
                        (m[j] - green[j], grad)
                    };
                    let pair = |d: isize| {
                        let ((a, ga), (b, gb)) = (est(-d), est(d));
                        (gb * a + ga * b) / (ga + gb)
                    };
                    let k = refined(&pq, i);
                    p[x] = (green[i] + k * pair(wi - 1) + (1.0 - k) * pair(wi + 1)).max(0.0);
                }
                p
            })
            .collect();

        let done = rgb.clone();
        rgb.par_iter_mut().enumerate().for_each(|(i, p)| {
            if col[i] != 1 || !interior(i, BORDER) {
                return;
            }
            let k = refined(&vh, i);
            for x in [0usize, 2] {
                let est = |d: isize| {
                    let j = (i as isize + d) as usize;
                    let k3 = (i as isize + 3 * d) as usize;
                    let o = (i as isize - d) as usize;
                    let grad = EPS
                        + (green[i] - green[(i as isize + 2 * d) as usize]).abs()
                        + (done[j][x] - done[o][x]).abs()
                        + (done[j][x] - done[k3][x]).abs();
                    (done[j][x] - done[j][1], grad)
                };
                let pair = |d: isize| {
                    let ((a, ga), (b, gb)) = (est(-d), est(d));
                    (gb * a + ga * b) / (ga + gb)
                };
                p[x] = (green[i] + k * pair(1) + (1.0 - k) * pair(wi)).max(0.0);
            }
        });

        rgb
    }

    #[test]
    fn tiled_rcd_matches_reference() {
        let patterns = [
            ("RGGB", [[0usize, 1], [1, 2]]),
            ("BGGR", [[2, 1], [1, 0]]),
            ("GRBG", [[1, 0], [2, 1]]),
            ("GBRG", [[1, 2], [0, 1]]),
        ];
        for (name, p) in patterns {
            let color = move |r: usize, c: usize| p[r & 1][c & 1];
            for (w, h) in [(16, 12), (64, 48), (137, 95), (260, 140)] {
                let truth = scene(w, h);
                let m: Vec<f32> = truth
                    .iter()
                    .enumerate()
                    .map(|(i, px)| px[color(i / w, i % w)])
                    .collect();
                let got = rcd(&m, w, h, color);
                let want = rcd_reference(&m, w, h, color);
                assert_eq!(got.len(), want.len());
                for (i, (a, b)) in got.iter().zip(&want).enumerate() {
                    for k in 0..3 {
                        assert_eq!(
                            a[k].to_bits(),
                            b[k].to_bits(),
                            "{name} {w}x{h} at {i} channel {k}: {a:?} vs {b:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn flat_colour_is_reproduced_exactly() {
        let (w, h) = (32, 24);
        let img = vec![[0.6f32, 0.4, 0.2]; w * h];
        let out = rcd(&mosaic(&img, w), w, h, rggb);
        for p in &out {
            for c in 0..3 {
                assert!((p[c] - img[0][c]).abs() < 1e-4, "{p:?}");
            }
        }
    }

    /// Better than rawler's PPG (used before) and plain averaging on edges
    /// and fine detail.
    #[test]
    fn beats_ppg_and_bilinear() {
        use rawler::cfa::{CFA, PlaneColor};
        use rawler::imgop::sensor::Demosaic;
        use rawler::imgop::sensor::bayer::ppg::PPGDemosaic;
        use rawler::pixarray::PixF32;
        let (w, h) = (384, 288);
        let truth = scene(w, h);
        let m = mosaic(&truth, w);
        let ours = rcd(&m, w, h, rggb);
        let cfa = CFA::new("RGGB");
        let pixels = PixF32::new_with(m.clone(), w, h);
        let ppg = PPGDemosaic::new().demosaic(&pixels, &cfa, &PlaneColor::default(), pixels.rect());
        let col: Vec<u8> = (0..w * h).map(|i| rggb(i / w, i % w) as u8).collect();
        let avg = average_fill(&m, w, h, &col, 0);
        let (q_ours, q_ppg, q_avg) = (
            quality(&ours, &truth, w, h),
            quality(&ppg.data, &truth, w, h),
            quality(&avg, &truth, w, h),
        );
        eprintln!(
            "demosaic PSNR / false colour: rcd {:.2} dB {:.4} | ppg {:.2} dB {:.4} | average {:.2} dB {:.4}",
            q_ours.0, q_ours.1, q_ppg.0, q_ppg.1, q_avg.0, q_avg.1
        );
        assert!(q_ours.0 > q_ppg.0, "PSNR {} vs PPG {}", q_ours.0, q_ppg.0);
        assert!(
            q_ours.1 < q_ppg.1,
            "false colour {} vs PPG {}",
            q_ours.1,
            q_ppg.1
        );
    }
}

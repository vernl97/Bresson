use std::borrow::Cow;

use super::TILE;
use super::orient::source_index_map;
use super::transform::straightened_size;

/// Full geometry chain: quarter turns, flip, straighten, crop.
///
/// Fused into one pass: the turned-space coordinates of each output pixel are
/// computed through the straightening, then mapped straight to the source, so
/// no intermediate frames are allocated and cropped-away pixels are never
/// sampled. The result is identical to chaining the separate steps.
pub(crate) fn geometry_cow<'a>(
    data: Cow<'a, [[f32; 3]]>,
    w: usize,
    h: usize,
    rotation: u8,
    flip_h: bool,
    straighten_deg: f32,
    insets: [f32; 4],
) -> (Cow<'a, [[f32; 3]]>, usize, usize) {
    let rotation = rotation % 4;
    if rotation == 0 && !flip_h && straighten_deg.abs() < 0.01 && insets.iter().all(|v| *v <= 0.0) {
        return (data, w, h);
    }
    let (tw, th) = if rotation % 2 == 1 { (h, w) } else { (w, h) };
    let angle = (straighten_deg.abs() >= 0.01 && tw >= 2 && th >= 2).then(|| {
        let a = straighten_deg.to_radians();
        (a.cos(), a.sin())
    });
    let (sw, sh) = match angle {
        Some((c, s)) => straightened_size(tw as f32, th as f32, c, s),
        None => (tw, th),
    };
    let inset = |v: f32, size: usize| ((v.clamp(0.0, 45.0) / 100.0) * size as f32) as usize;
    let (l, t) = (inset(insets[0], sw), inset(insets[1], sh));
    let (r, b) = (inset(insets[2], sw), inset(insets[3], sh));
    let ow = sw.saturating_sub(l + r).max(1);
    let oh = sh.saturating_sub(t + b).max(1);
    if angle.is_none() && rotation == 0 && !flip_h && l == 0 && t == 0 && (ow, oh) == (tw, th) {
        return (data, w, h);
    }
    let src = &data[..];
    // Turned-space pixel (tx, ty) → flat source index, as one affine map.
    let (origin, step_x, step_y) = source_index_map(w, h, rotation, flip_h);
    let base = origin + l as isize * step_x + t as isize * step_y;
    let mut out = vec![[0.0f32; 3]; ow * oh];
    use rayon::prelude::*;
    match angle {
        Some((c, s)) => {
            let (wf, hf) = (tw as f32, th as f32);
            let (cx, cy) = ((wf - 1.0) / 2.0, (hf - 1.0) / 2.0);
            let (ox, oy) = ((sw as f32 - 1.0) / 2.0, (sh as f32 - 1.0) / 2.0);
            let dx0 = l as f32 - ox;
            // Walk 32-row bands in 32-column tiles. With `c ≈ 1` a step along
            // `x` moves the source by `step_x ≈ ±w`, i.e. a column stride, so
            // the tile keeps the rows it walks hot instead of thrashing.
            out.par_chunks_mut(TILE * ow)
                .enumerate()
                .for_each(|(band, part)| {
                    let by0 = band * TILE;
                    let by1 = (by0 + TILE).min(oh);
                    let band_out = &mut part[..(by1 - by0) * ow];
                    let mut axes = [(0.0f32, 0.0f32); TILE];
                    for (yy, axis) in axes.iter_mut().enumerate().take(by1 - by0) {
                        let y = by0 + yy;
                        let ty = (t + y) as f32 - oy;
                        *axis = (cx + dx0 * c + ty * s, cy - dx0 * s + ty * c);
                    }
                    for x0 in (0..ow).step_by(TILE) {
                        let x1 = (x0 + TILE).min(ow);
                        for (yy, row) in band_out.chunks_mut(ow).enumerate() {
                            let (sx0, sy0) = axes[yy];
                            for (x, p) in row.iter_mut().enumerate().take(x1).skip(x0) {
                                let xf = x as f32;
                                let sx = (sx0 + xf * c).clamp(0.0, wf - 1.001);
                                let sy = (sy0 - xf * s).clamp(0.0, hf - 1.001);
                                let (ix, iy) = (sx as usize, sy as usize);
                                let (fx, fy) = (sx - ix as f32, sy - iy as f32);
                                let i00 = origin + ix as isize * step_x + iy as isize * step_y;
                                let a = src[i00 as usize];
                                let b = src[(i00 + step_x) as usize];
                                let cc = src[(i00 + step_y) as usize];
                                let d = src[(i00 + step_x + step_y) as usize];
                                let (rx, ry) = (1.0 - fx, 1.0 - fy);
                                let (w00, w10, w01, w11) = (rx * ry, fx * ry, rx * fy, fx * fy);
                                *p = [
                                    a[0] * w00 + b[0] * w10 + cc[0] * w01 + d[0] * w11,
                                    a[1] * w00 + b[1] * w10 + cc[1] * w01 + d[1] * w11,
                                    a[2] * w00 + b[2] * w10 + cc[2] * w01 + d[2] * w11,
                                ];
                            }
                        }
                    }
                });
        }
        None if rotation == 0 && !flip_h => {
            // Cropping only: every output row is one contiguous source slice.
            out.par_chunks_mut(ow).enumerate().for_each(|(y, row)| {
                let start = (t + y) * w + l;
                row.copy_from_slice(&src[start..start + ow]);
            });
        }
        None if rotation % 2 == 1 => {
            // Tiled so a 90°/270° turn reads source rows instead of striding
            // down whole columns for every output row.
            out.par_chunks_mut(TILE * ow)
                .enumerate()
                .for_each(|(band, part)| {
                    let by0 = band * TILE;
                    let by1 = (by0 + TILE).min(oh);
                    let band_out = &mut part[..(by1 - by0) * ow];
                    for x0 in (0..ow).step_by(TILE) {
                        let x1 = (x0 + TILE).min(ow);
                        for (yy, row) in band_out.chunks_mut(ow).enumerate() {
                            let y = by0 + yy;
                            let row_base = base + y as isize * step_y;
                            let mut idx = row_base + x0 as isize * step_x;
                            for p in row.iter_mut().take(x1).skip(x0) {
                                *p = src[idx as usize];
                                idx += step_x;
                            }
                        }
                    }
                });
        }
        None => {
            out.par_chunks_mut(ow).enumerate().for_each(|(y, row)| {
                let mut idx = base + y as isize * step_y;
                for p in row.iter_mut() {
                    *p = src[idx as usize];
                    idx += step_x;
                }
            });
        }
    }
    (Cow::Owned(out), ow, oh)
}

/// Full geometry chain: quarter turns, flip, straighten, crop.
pub fn geometry(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    rotation: u8,
    flip_h: bool,
    straighten_deg: f32,
    insets: [f32; 4],
) -> (Vec<[f32; 3]>, usize, usize) {
    let (d, nw, nh) = geometry_cow(
        Cow::Borrowed(data),
        w,
        h,
        rotation,
        flip_h,
        straighten_deg,
        insets,
    );
    (d.into_owned(), nw, nh)
}

//! Pixel geometry on decoded frames: orientation, quarter turns, fine
//! straightening, cropping, downscaling, and the source↔view coordinate map
//! that mirrors the geometry chain.

use std::borrow::Cow;

use rawler::Orientation;

/// Side of the cache-tiled transpose blocks (see [`remap`]).
const TILE: usize = 32;

/// Size of a `w`×`h` frame after orientation `o`.
fn oriented_size(w: usize, h: usize, o: Orientation) -> (usize, usize) {
    match o {
        Orientation::Normal
        | Orientation::Unknown
        | Orientation::HorizontalFlip
        | Orientation::Rotate180
        | Orientation::VerticalFlip => (w, h),
        Orientation::Transpose
        | Orientation::Rotate90
        | Orientation::Transverse
        | Orientation::Rotate270 => (h, w),
    }
}

/// Source pixel that orientation `o` puts at output pixel `(x, y)`.
fn oriented_source(w: usize, h: usize, o: Orientation, x: usize, y: usize) -> (usize, usize) {
    match o {
        Orientation::Normal | Orientation::Unknown => (x, y),
        Orientation::HorizontalFlip => (w - 1 - x, y),
        Orientation::Rotate180 => (w - 1 - x, h - 1 - y),
        Orientation::VerticalFlip => (x, h - 1 - y),
        Orientation::Transpose => (y, x),
        Orientation::Rotate90 => (y, h - 1 - x),
        Orientation::Transverse => (w - 1 - y, h - 1 - x),
        Orientation::Rotate270 => (w - 1 - y, x),
    }
}

/// Source pixel that `quarter_turns` clockwise turns put at `(x, y)` of the
/// turned frame (before the optional horizontal flip).
#[cfg(test)]
#[inline]
fn turned_source(w: usize, h: usize, rotation: u8, x: usize, y: usize) -> (usize, usize) {
    match rotation % 4 {
        1 => (y, h - 1 - x),
        2 => (w - 1 - x, h - 1 - y),
        3 => (w - 1 - y, x),
        _ => (x, y),
    }
}

/// The whole turn/flip composition as one affine map on the flat source index:
/// turned pixel `(tx, ty)` reads `origin + tx * step_x + ty * step_y`.
///
/// Every one of the eight dihedral orientations is a rotation plus an optional
/// horizontal flip, and each maps `tx`/`ty` onto a source axis with a constant
/// stride, so the inner loops need no per-pixel `match`.
#[inline]
fn source_index_map(w: usize, h: usize, rotation: u8, flip_h: bool) -> (isize, isize, isize) {
    let (w, h) = (w as isize, h as isize);
    match (rotation % 4, flip_h) {
        (0, false) => (0, 1, w),
        (0, true) => (w - 1, -1, w),
        (1, false) => ((h - 1) * w, -w, 1),
        (1, true) => (0, w, 1),
        (2, false) => ((h - 1) * w + w - 1, -1, -w),
        (2, true) => ((h - 1) * w, 1, -w),
        (3, false) => (w - 1, w, -1),
        _ => ((h - 1) * w + w - 1, -w, -1),
    }
}

/// `data` remapped under `o`, or `None` when `o` leaves it untouched.
fn remap(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    o: Orientation,
) -> Option<(Vec<[f32; 3]>, usize, usize)> {
    if matches!(o, Orientation::Normal | Orientation::Unknown) {
        return None;
    }
    let (nw, nh) = oriented_size(w, h, o);
    let mut out = vec![[0.0f32; 3]; nw * nh];
    if nw > 0 && nh > 0 {
        use rayon::prelude::*;
        let transposing = matches!(
            o,
            Orientation::Transpose
                | Orientation::Rotate90
                | Orientation::Transverse
                | Orientation::Rotate270
        );
        if transposing {
            // Transposes read a source column per output row, so walk
            // 32×32 output tiles: the source rows they need stay in L1.
            out.par_chunks_mut(TILE * nw)
                .enumerate()
                .for_each(|(band, part)| {
                    let y0 = band * TILE;
                    let y1 = (y0 + TILE).min(nh);
                    let rows = &mut part[..(y1 - y0) * nw];
                    for x0 in (0..nw).step_by(TILE) {
                        let x1 = (x0 + TILE).min(nw);
                        for (yy, row) in rows.chunks_mut(nw).enumerate() {
                            let y = y0 + yy;
                            for (x, p) in row.iter_mut().enumerate().take(x1).skip(x0) {
                                let (sx, sy) = oriented_source(w, h, o, x, y);
                                *p = data[sy * w + sx];
                            }
                        }
                    }
                });
        } else {
            out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
                for (x, p) in row.iter_mut().enumerate() {
                    let (sx, sy) = oriented_source(w, h, o, x, y);
                    *p = data[sy * w + sx];
                }
            });
        }
    }
    Some((out, nw, nh))
}

/// Apply an EXIF orientation.
pub fn orient_in_place(data: &mut Vec<[f32; 3]>, w: &mut usize, h: &mut usize, o: Orientation) {
    if let Some((out, nw, nh)) = remap(&data[..], *w, *h, o) {
        *data = out;
        *w = nw;
        *h = nh;
    }
}

fn rotate_flip_cow<'a>(
    data: Cow<'a, [[f32; 3]]>,
    w: usize,
    h: usize,
    quarter_turns: u8,
    flip_h: bool,
) -> (Cow<'a, [[f32; 3]]>, usize, usize) {
    let o = match quarter_turns % 4 {
        1 => Orientation::Rotate90,
        2 => Orientation::Rotate180,
        3 => Orientation::Rotate270,
        _ => Orientation::Normal,
    };
    if !flip_h {
        return match remap(&data, w, h, o) {
            Some((d, nw, nh)) => (Cow::Owned(d), nw, nh),
            None => (data, w, h),
        };
    }
    // The flip happens in turned space, so compose it into the one remap pass.
    let (nw, nh) = oriented_size(w, h, o);
    let src = &data[..];
    use rayon::prelude::*;
    let out = (0..nh)
        .into_par_iter()
        .flat_map_iter(|y| {
            (0..nw).map(move |x| {
                let (fx, fy) = (nw - 1 - x, y);
                let (sx, sy) = oriented_source(w, h, o, fx, fy);
                src[sy * w + sx]
            })
        })
        .collect();
    (Cow::Owned(out), nw, nh)
}

/// Rotate by quarter turns clockwise and optionally flip horizontally.
pub fn rotate_flip(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    quarter_turns: u8,
    flip_h: bool,
) -> (Vec<[f32; 3]>, usize, usize) {
    let (d, nw, nh) = rotate_flip_cow(Cow::Borrowed(data), w, h, quarter_turns, flip_h);
    (d.into_owned(), nw, nh)
}

/// Area-averaging downscale so the long edge is at most `max`.
pub fn downscale(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    max: usize,
) -> (Vec<[f32; 3]>, usize, usize) {
    let long = w.max(h);
    if long <= max || w == 0 || h == 0 {
        return (data.to_vec(), w, h);
    }
    let scale = max as f64 / long as f64;
    let nw = ((w as f64 * scale).round() as usize).max(1);
    let nh = ((h as f64 * scale).round() as usize).max(1);
    // Column bounds depend only on `x`, so work them out once.
    let xb: Vec<(usize, usize)> = (0..nw)
        .map(|x| {
            let x0 = x * w / nw;
            (x0, ((x + 1) * w / nw).max(x0 + 1).min(w))
        })
        .collect();
    let mut out = vec![[0.0f32; 3]; nw * nh];
    use rayon::prelude::*;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let y0 = y * h / nh;
        let y1 = ((y + 1) * h / nh).max(y0 + 1).min(h);
        for (x, p) in row.iter_mut().enumerate() {
            let (x0, x1) = xb[x];
            let mut s = [0.0f32; 3];
            for line in data[y0 * w..y1 * w].chunks_exact(w) {
                for q in &line[x0..x1] {
                    s[0] += q[0];
                    s[1] += q[1];
                    s[2] += q[2];
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            *p = [s[0] / n, s[1] / n, s[2] / n];
        }
    });
    (out, nw, nh)
}

#[cfg(test)]
fn crop_rect(w: usize, h: usize, insets: [f32; 4]) -> Option<(usize, usize, usize, usize)> {
    if insets.iter().all(|v| *v <= 0.0) {
        return None;
    }
    let l = ((insets[0].clamp(0.0, 45.0) / 100.0) * w as f32) as usize;
    let t = ((insets[1].clamp(0.0, 45.0) / 100.0) * h as f32) as usize;
    let r = ((insets[2].clamp(0.0, 45.0) / 100.0) * w as f32) as usize;
    let b = ((insets[3].clamp(0.0, 45.0) / 100.0) * h as f32) as usize;
    let nw = w.saturating_sub(l + r).max(1);
    let nh = h.saturating_sub(t + b).max(1);
    // The rounded insets can vanish on a small frame; keep the input then.
    if l == 0 && t == 0 && nw == w && nh == h {
        return None;
    }
    Some((l, t, nw, nh))
}

#[cfg(test)]
fn crop_cow<'a>(
    data: Cow<'a, [[f32; 3]]>,
    w: usize,
    h: usize,
    insets: [f32; 4],
) -> (Cow<'a, [[f32; 3]]>, usize, usize) {
    let Some((l, t, nw, nh)) = crop_rect(w, h, insets) else {
        return (data, w, h);
    };
    let mut out = vec![[0.0f32; 3]; nw * nh];
    let src = &data[..];
    use rayon::prelude::*;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let start = (t + y) * w + l;
        row.copy_from_slice(&src[start..start + nw]);
    });
    (Cow::Owned(out), nw, nh)
}

/// Crop by insets in percent [left, top, right, bottom].
#[cfg(test)]
pub fn crop(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    insets: [f32; 4],
) -> (Vec<[f32; 3]>, usize, usize) {
    let (d, nw, nh) = crop_cow(Cow::Borrowed(data), w, h, insets);
    (d.into_owned(), nw, nh)
}

/// Size of the rectangle [`straighten`] keeps, for the angle's cosine and sine.
fn straightened_size(wf: f32, hf: f32, c: f32, s: f32) -> (usize, usize) {
    let sc = (hf / (hf * c.abs() + wf * s.abs())).min(wf / (wf * c.abs() + hf * s.abs()));
    (((wf * sc) as usize).max(1), ((hf * sc) as usize).max(1))
}

fn straighten_cow<'a>(
    data: Cow<'a, [[f32; 3]]>,
    w: usize,
    h: usize,
    deg: f32,
) -> (Cow<'a, [[f32; 3]]>, usize, usize) {
    if deg.abs() < 0.01 || w < 2 || h < 2 {
        return (data, w, h);
    }
    let data = &data[..];
    let th = deg.to_radians();
    let (c, s) = (th.cos(), th.sin());
    let (wf, hf) = (w as f32, h as f32);
    let (nw, nh) = straightened_size(wf, hf, c, s);
    let (cx, cy) = ((wf - 1.0) / 2.0, (hf - 1.0) / 2.0);
    let (ox, oy) = ((nw as f32 - 1.0) / 2.0, (nh as f32 - 1.0) / 2.0);
    use rayon::prelude::*;
    let out = (0..nh)
        .into_par_iter()
        .flat_map_iter(|y| {
            // `dx = x - ox`, so the per-row part of the source coordinates is
            // fixed and the loop only adds `x * c` / `-x * s`.
            let dy = y as f32 - oy;
            let sx0 = cx - ox * c + dy * s;
            let sy0 = cy + ox * s + dy * c;
            (0..nw).map(move |x| {
                let xf = x as f32;
                let sx = (sx0 + xf * c).clamp(0.0, wf - 1.001);
                let sy = (sy0 - xf * s).clamp(0.0, hf - 1.001);
                let (x0, y0) = (sx as usize, sy as usize);
                let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                let p = |xx: usize, yy: usize| data[yy * w + xx];
                let (a, b, cc, d) = (p(x0, y0), p(x0 + 1, y0), p(x0, y0 + 1), p(x0 + 1, y0 + 1));
                let (rx, ry) = (1.0 - fx, 1.0 - fy);
                let (w00, w10, w01, w11) = (rx * ry, fx * ry, rx * fy, fx * fy);
                [
                    a[0] * w00 + b[0] * w10 + cc[0] * w01 + d[0] * w11,
                    a[1] * w00 + b[1] * w10 + cc[1] * w01 + d[1] * w11,
                    a[2] * w00 + b[2] * w10 + cc[2] * w01 + d[2] * w11,
                ]
            })
        })
        .collect();
    (Cow::Owned(out), nw, nh)
}

/// Fine rotation (degrees, clockwise) with bilinear sampling, cropped to the
/// largest rectangle of the original aspect ratio that contains no border.
pub fn straighten(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    deg: f32,
) -> (Vec<[f32; 3]>, usize, usize) {
    let (d, nw, nh) = straighten_cow(Cow::Borrowed(data), w, h, deg);
    (d.into_owned(), nw, nh)
}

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
    let at = |tx: usize, ty: usize| -> usize {
        (origin + tx as isize * step_x + ty as isize * step_y) as usize
    };
    let mut out = vec![[0.0f32; 3]; ow * oh];
    use rayon::prelude::*;
    match angle {
        Some((c, s)) => {
            let (wf, hf) = (tw as f32, th as f32);
            let (cx, cy) = ((wf - 1.0) / 2.0, (hf - 1.0) / 2.0);
            let (ox, oy) = ((sw as f32 - 1.0) / 2.0, (sh as f32 - 1.0) / 2.0);
            // Walk 32-row bands in 32-column tiles. With `c ≈ 1` a step along
            // `x` moves the source by `step_x ≈ ±w`, i.e. a column stride, so
            // the tile keeps the rows it walks hot instead of thrashing.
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
                            let ty = (t + y) as f32 - oy;
                            let sx0 = cx + (l as f32 - ox) * c + ty * s;
                            let sy0 = cy - (l as f32 - ox) * s + ty * c;
                            for (x, p) in row.iter_mut().enumerate().take(x1).skip(x0) {
                                let xf = x as f32;
                                let sx = (sx0 + xf * c).clamp(0.0, wf - 1.001);
                                let sy = (sy0 - xf * s).clamp(0.0, hf - 1.001);
                                let (ix, iy) = (sx as usize, sy as usize);
                                let (fx, fy) = (sx - ix as f32, sy - iy as f32);
                                let i00 = at(ix, iy) as isize;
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
                            for (x, p) in row.iter_mut().enumerate().take(x1).skip(x0) {
                                *p = src[at(l + x, t + y)];
                            }
                        }
                    }
                });
        }
        None => {
            out.par_chunks_mut(ow).enumerate().for_each(|(y, row)| {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = src[at(l + x, t + y)];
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

/// Where [`geometry`] puts a source pixel, and back. Coordinates are in pixels, a
/// pixel's centre at its index, and geometry never resamples, so one source pixel
/// stays one output pixel in size.
#[derive(Debug, Clone, Copy)]
pub struct GeometryMap {
    src: (f32, f32),
    rotation: u8,
    flip_h: bool,
    /// Size after the quarter turns.
    turned: (f32, f32),
    /// Cosine and sine of the fine rotation.
    angle: Option<(f32, f32)>,
    /// Size after straightening.
    straight: (f32, f32),
    offset: (f32, f32),
    /// The size [`geometry`] returns.
    pub out: (usize, usize),
}

impl GeometryMap {
    pub fn new(
        w: usize,
        h: usize,
        rotation: u8,
        flip_h: bool,
        straighten_deg: f32,
        insets: [f32; 4],
    ) -> Self {
        let rotation = rotation % 4;
        let (tw, th) = if rotation % 2 == 1 { (h, w) } else { (w, h) };
        let angle = (straighten_deg.abs() >= 0.01 && tw >= 2 && th >= 2).then(|| {
            let a = straighten_deg.to_radians();
            (a.cos(), a.sin())
        });
        let (sw, sh) = match angle {
            Some((c, s)) => straightened_size(tw as f32, th as f32, c, s),
            None => (tw, th),
        };
        // As `crop` works them out.
        let inset = |v: f32, size: usize| ((v.clamp(0.0, 45.0) / 100.0) * size as f32) as usize;
        let (l, t) = (inset(insets[0], sw), inset(insets[1], sh));
        let (r, b) = (inset(insets[2], sw), inset(insets[3], sh));
        Self {
            src: (w as f32, h as f32),
            rotation,
            flip_h,
            turned: (tw as f32, th as f32),
            angle,
            straight: (sw as f32, sh as f32),
            offset: (l as f32, t as f32),
            out: (
                sw.saturating_sub(l + r).max(1),
                sh.saturating_sub(t + b).max(1),
            ),
        }
    }

    /// Source pixel to output pixel.
    pub fn to_view(self, x: f32, y: f32) -> (f32, f32) {
        let (w, h) = self.src;
        let (mut x, mut y) = match self.rotation {
            1 => (h - 1.0 - y, x),
            2 => (w - 1.0 - x, h - 1.0 - y),
            3 => (y, w - 1.0 - x),
            _ => (x, y),
        };
        if self.flip_h {
            x = self.turned.0 - 1.0 - x;
        }
        if let Some((c, s)) = self.angle {
            let (sx, sy) = (
                x - (self.turned.0 - 1.0) / 2.0,
                y - (self.turned.1 - 1.0) / 2.0,
            );
            x = (self.straight.0 - 1.0) / 2.0 + sx * c - sy * s;
            y = (self.straight.1 - 1.0) / 2.0 + sx * s + sy * c;
        }
        (x - self.offset.0, y - self.offset.1)
    }

    /// Output pixel to source pixel.
    pub fn to_source(self, x: f32, y: f32) -> (f32, f32) {
        let (mut x, mut y) = (x + self.offset.0, y + self.offset.1);
        if let Some((c, s)) = self.angle {
            let (dx, dy) = (
                x - (self.straight.0 - 1.0) / 2.0,
                y - (self.straight.1 - 1.0) / 2.0,
            );
            x = (self.turned.0 - 1.0) / 2.0 + dx * c + dy * s;
            y = (self.turned.1 - 1.0) / 2.0 - dx * s + dy * c;
        }
        if self.flip_h {
            x = self.turned.0 - 1.0 - x;
        }
        let (w, h) = self.src;
        match self.rotation {
            1 => (y, h - 1.0 - x),
            2 => (w - 1.0 - x, h - 1.0 - y),
            3 => (w - 1.0 - y, x),
            _ => (x, y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_geometry_map_finds_a_pixel_where_geometry_puts_it() {
        let (w, h) = (90usize, 60usize);
        for rotation in 0..4u8 {
            for flip in [false, true] {
                for angle in [0.0f32, 3.0, -7.5] {
                    for insets in [[0.0; 4], [10.0, 5.0, 20.0, 15.0]] {
                        let (sx, sy) = (40usize, 30usize);
                        // A smooth blob, so its centre survives bilinear resampling.
                        let mut d = vec![[0.0f32; 3]; w * h];
                        for dy in -3..=3isize {
                            for dx in -3..=3isize {
                                let v = 1.0 - (dx * dx + dy * dy) as f32 / 20.0;
                                d[(sy as isize + dy) as usize * w + (sx as isize + dx) as usize] =
                                    [v.max(0.0); 3];
                            }
                        }
                        let (out, ow, oh) = geometry(&d, w, h, rotation, flip, angle, insets);
                        let map = GeometryMap::new(w, h, rotation, flip, angle, insets);
                        assert_eq!(map.out, (ow, oh));
                        let (mut mx, mut my, mut m) = (0.0f32, 0.0f32, 0.0f32);
                        for (k, p) in out.iter().enumerate() {
                            mx += (k % ow) as f32 * p[0];
                            my += (k / ow) as f32 * p[0];
                            m += p[0];
                        }
                        let (vx, vy) = map.to_view(sx as f32, sy as f32);
                        let (dx, dy) = (mx / m - vx, my / m - vy);
                        assert!(
                            dx.abs() < 0.3 && dy.abs() < 0.3,
                            "rot {rotation} flip {flip} angle {angle}: off by {dx},{dy}"
                        );
                        let (bx, by) = map.to_source(vx, vy);
                        assert!((bx - sx as f32).abs() < 1e-3 && (by - sy as f32).abs() < 1e-3);
                    }
                }
            }
        }
    }

    #[test]
    fn the_source_index_map_matches_the_turn_flip_geometry() {
        let (w, h) = (7usize, 5usize);
        for rotation in 0..4u8 {
            for flip_h in [false, true] {
                let (tw, th) = if rotation % 2 == 1 { (h, w) } else { (w, h) };
                let (origin, step_x, step_y) = source_index_map(w, h, rotation, flip_h);
                for ty in 0..th {
                    for tx in 0..tw {
                        let (fx, fy) = if flip_h { (tw - 1 - tx, ty) } else { (tx, ty) };
                        let (sx, sy) = turned_source(w, h, rotation, fx, fy);
                        let got = (origin + tx as isize * step_x + ty as isize * step_y) as usize;
                        assert_eq!(
                            got,
                            sy * w + sx,
                            "rot {rotation} flip {flip_h} at ({tx}, {ty})"
                        );
                    }
                }
            }
        }
    }

    /// The pre-fusion formulation: per-pixel source coordinates and `get`.
    fn geometry_reference(
        data: &[[f32; 3]],
        w: usize,
        h: usize,
        rotation: u8,
        flip_h: bool,
        straighten_deg: f32,
        insets: [f32; 4],
    ) -> (Vec<[f32; 3]>, usize, usize) {
        let rotation = rotation % 4;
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
        let get = |tx: usize, ty: usize| -> [f32; 3] {
            let (fx, fy) = if flip_h { (tw - 1 - tx, ty) } else { (tx, ty) };
            let (sx, sy) = turned_source(w, h, rotation, fx, fy);
            data[sy * w + sx]
        };
        let mut out = vec![[0.0f32; 3]; ow * oh];
        for y in 0..oh {
            for x in 0..ow {
                let p = match angle {
                    Some((c, s)) => {
                        let (wf, hf) = (tw as f32, th as f32);
                        let (cx, cy) = ((wf - 1.0) / 2.0, (hf - 1.0) / 2.0);
                        let (ox, oy) = ((sw as f32 - 1.0) / 2.0, (sh as f32 - 1.0) / 2.0);
                        let (dx, dy) = ((l + x) as f32 - ox, (t + y) as f32 - oy);
                        let sx = (cx + dx * c + dy * s).clamp(0.0, wf - 1.001);
                        let sy = (cy - dx * s + dy * c).clamp(0.0, hf - 1.001);
                        let (x0, y0) = (sx as usize, sy as usize);
                        let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                        let (a, b, cc, d) = (
                            get(x0, y0),
                            get(x0 + 1, y0),
                            get(x0, y0 + 1),
                            get(x0 + 1, y0 + 1),
                        );
                        [0, 1, 2].map(|k| {
                            (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy)
                                + (cc[k] * (1.0 - fx) + d[k] * fx) * fy
                        })
                    }
                    None => get(l + x, t + y),
                };
                out[y * ow + x] = p;
            }
        }
        (out, ow, oh)
    }

    #[test]
    fn the_fused_geometry_matches_the_separate_steps() {
        let (w, h) = (37usize, 23usize);
        // A linear ramp: bilinear sampling reproduces it exactly, so any real
        // difference can only come from a wrong index or weight.
        let data: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                [
                    x * 0.31 + y * 0.17,
                    x * 0.11 - y * 0.29 + 5.0,
                    (x + y) * 0.05,
                ]
            })
            .collect();
        for rotation in 0..4u8 {
            for flip_h in [false, true] {
                for angle in [0.0f32, 1.7, -7.5, 12.3] {
                    for insets in [[0.0; 4], [5.0; 4], [10.0, 5.0, 20.0, 15.0]] {
                        let (got, gw, gh) = geometry(&data, w, h, rotation, flip_h, angle, insets);
                        let (want, ww, wh) =
                            geometry_reference(&data, w, h, rotation, flip_h, angle, insets);
                        assert_eq!(
                            (gw, gh),
                            (ww, wh),
                            "size rot {rotation} flip {flip_h} angle {angle} insets {insets:?}"
                        );
                        for (i, (a, b)) in got.iter().zip(&want).enumerate() {
                            for k in 0..3 {
                                assert!(
                                    (a[k] - b[k]).abs() <= 1e-5,
                                    "rot {rotation} flip {flip_h} angle {angle} insets {insets:?} \
                                     at {i} channel {k}: {} vs {}",
                                    a[k],
                                    b[k]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

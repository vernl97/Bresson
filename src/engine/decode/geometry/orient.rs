use rawler::Orientation;

use super::TILE;

/// Source pixel that `quarter_turns` clockwise turns put at `(x, y)` of the
/// turned frame (before the optional horizontal flip).
#[cfg(test)]
#[inline]
pub(super) fn turned_source(
    w: usize,
    h: usize,
    rotation: u8,
    x: usize,
    y: usize,
) -> (usize, usize) {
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
pub(super) fn source_index_map(
    w: usize,
    h: usize,
    rotation: u8,
    flip_h: bool,
) -> (isize, isize, isize) {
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

/// `Orientation` as a quarter-turn + horizontal-flip pair; `None` when the
/// orientation leaves the pixels unchanged.
fn orientation_parts(o: Orientation) -> Option<(u8, bool)> {
    match o {
        Orientation::Normal | Orientation::Unknown => None,
        Orientation::HorizontalFlip => Some((0, true)),
        Orientation::Rotate180 => Some((2, false)),
        Orientation::VerticalFlip => Some((2, true)),
        Orientation::Transpose => Some((1, true)),
        Orientation::Rotate90 => Some((1, false)),
        Orientation::Transverse => Some((3, true)),
        Orientation::Rotate270 => Some((3, false)),
    }
}

/// Remap `data` through the turn/flip pair using the affine source map.
fn remap_parts(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    rotation: u8,
    flip_h: bool,
) -> (Vec<[f32; 3]>, usize, usize) {
    let rotation = rotation % 4;
    let (nw, nh) = if rotation % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = vec![[0.0f32; 3]; nw * nh];
    if nw > 0 && nh > 0 && w > 0 && h > 0 {
        let (origin, step_x, step_y) = source_index_map(w, h, rotation, flip_h);
        let src = data;
        use rayon::prelude::*;
        if rotation % 2 == 1 {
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
                            let ty = y0 + yy;
                            let mut idx = origin + ty as isize * step_y + x0 as isize * step_x;
                            for p in row.iter_mut().take(x1).skip(x0) {
                                *p = src[idx as usize];
                                idx += step_x;
                            }
                        }
                    }
                });
        } else {
            out.par_chunks_mut(nw).enumerate().for_each(|(ty, row)| {
                let mut idx = origin + ty as isize * step_y;
                for p in row.iter_mut() {
                    *p = src[idx as usize];
                    idx += step_x;
                }
            });
        }
    }
    (out, nw, nh)
}

/// Apply an EXIF orientation.
pub fn orient_in_place(data: &mut Vec<[f32; 3]>, w: &mut usize, h: &mut usize, o: Orientation) {
    match o {
        Orientation::Normal | Orientation::Unknown => {}
        Orientation::HorizontalFlip => {
            let n = *w * *h;
            data.truncate(n);
            if *w > 0 {
                for row in data.chunks_mut(*w) {
                    row.reverse();
                }
            }
        }
        Orientation::VerticalFlip => {
            let (ww, hh) = (*w, *h);
            data.truncate(ww * hh);
            if ww > 0 {
                for y in 0..hh / 2 {
                    let a = y * ww;
                    let b = (hh - 1 - y) * ww;
                    let (left, right) = data.split_at_mut(b);
                    left[a..a + ww].swap_with_slice(&mut right[..ww]);
                }
            }
        }
        Orientation::Rotate180 => {
            let n = *w * *h;
            data.truncate(n);
            data.reverse();
        }
        _ => {
            let Some((rotation, flip_h)) = orientation_parts(o) else {
                return;
            };
            let (out, nw, nh) = remap_parts(data, *w, *h, rotation, flip_h);
            *data = out;
            *w = nw;
            *h = nh;
        }
    }
}

/// Rotate by quarter turns clockwise and optionally flip horizontally.
pub fn rotate_flip(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    quarter_turns: u8,
    flip_h: bool,
) -> (Vec<[f32; 3]>, usize, usize) {
    let rotation = quarter_turns % 4;
    if rotation == 0 && !flip_h {
        return (data.to_vec(), w, h);
    }
    remap_parts(data, w, h, rotation, flip_h)
}

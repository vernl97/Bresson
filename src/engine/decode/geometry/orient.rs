use std::borrow::Cow;

use rawler::Orientation;

use super::TILE;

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

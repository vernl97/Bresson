//! Proxy decoding: fuse the area-average downscale into bitmap conversion, so
//! preview loads never materialise the full-resolution `[f32; 3]` frame.
//!
//! Every output pixel sums its source box in the exact order
//! [`super::geometry::downscale`] does (rows ascending, then columns), so
//! `load(path, Some(max))` is bit-identical to a full load followed by
//! `downscale`.

use rayon::prelude::*;

use super::bitmap::{self, PxLut};
use super::geometry::{downscale_bounds, downscale_size};
use super::icc;

pub(super) struct Plan {
    pub ow: usize,
    pub oh: usize,
    pub(super) xb: Vec<(usize, usize)>,
    pub(super) yb: Vec<(usize, usize)>,
}

impl Plan {
    /// A plan for downscaling `w`×`h` to `max`; `None` when it already fits.
    pub(super) fn new(w: usize, h: usize, max: usize) -> Option<Self> {
        let (ow, oh) = downscale_size(w, h, max)?;
        Some(Self {
            ow,
            oh,
            xb: downscale_bounds(w, ow),
            yb: downscale_bounds(h, oh),
        })
    }

    pub(super) fn finish(&self, oy: usize, row: &mut [[f32; 3]]) {
        let dy = self.yb[oy].1 - self.yb[oy].0;
        for (p, &(x0, x1)) in row.iter_mut().zip(&self.xb) {
            let n = (dy * (x1 - x0)) as f32;
            *p = [p[0] / n, p[1] / n, p[2] / n];
        }
    }
}

#[inline(always)]
fn load_px<S: Copy, F: Fn(usize, S) -> f32>(row: &[S], x: usize, stride: usize, f: &F) -> [f32; 3] {
    let p = &row[x * stride..x * stride + 3];
    [f(0, p[0]), f(1, p[1]), f(2, p[2])]
}

#[inline(always)]
fn add_px(s: &mut [f32; 3], p: [f32; 3]) {
    s[0] += p[0];
    s[1] += p[1];
    s[2] += p[2];
}

/// Add one source row into the output rows' box sums. Four pixels at a time
/// so the twelve table loads overlap; the additions stay in pixel order so
/// the float result matches the sequential `downscale` sum bit for bit.
fn accum_row<S: Copy, F: Fn(usize, S) -> f32>(
    row: &[S],
    stride: usize,
    sums: &mut [[f32; 3]],
    xb: &[(usize, usize)],
    f: F,
) {
    for (o, &(x0, x1)) in sums.iter_mut().zip(xb) {
        let mut s = *o;
        let mut x = x0;
        while x + 4 <= x1 {
            let (a, b, c, d) = (
                load_px(row, x, stride, &f),
                load_px(row, x + 1, stride, &f),
                load_px(row, x + 2, stride, &f),
                load_px(row, x + 3, stride, &f),
            );
            add_px(&mut s, a);
            add_px(&mut s, b);
            add_px(&mut s, c);
            add_px(&mut s, d);
            x += 4;
        }
        while x < x1 {
            add_px(&mut s, load_px(row, x, stride, &f));
            x += 1;
        }
        *o = s;
    }
}

/// Predictor-2 undo and box accumulation in one pass over an 8-bit row.
fn accum8_pred_row(
    row: &[u8],
    sums: &mut [[f32; 3]],
    xb: &[(usize, usize)],
    f: impl Fn(usize, u8) -> f32,
) {
    let mut acc = [0u8; 3];
    for (o, &(x0, x1)) in sums.iter_mut().zip(xb) {
        let mut s = *o;
        for x in x0..x1 {
            let p = &row[x * 3..x * 3 + 3];
            acc = [
                acc[0].wrapping_add(p[0]),
                acc[1].wrapping_add(p[1]),
                acc[2].wrapping_add(p[2]),
            ];
            s[0] += f(0, acc[0]);
            s[1] += f(1, acc[1]);
            s[2] += f(2, acc[2]);
        }
        *o = s;
    }
}

#[inline(always)]
fn sample16<const LE: bool>(b: &[u8]) -> u16 {
    let x = [b[0], b[1]];
    if LE {
        u16::from_le_bytes(x)
    } else {
        u16::from_be_bytes(x)
    }
}

/// Predictor-2 undo and box accumulation for a 16-bit row in file byte order.
fn accum16_pred_row<const LE: bool>(
    row: &[u8],
    sums: &mut [[f32; 3]],
    xb: &[(usize, usize)],
    f: impl Fn(usize, u16) -> f32,
) {
    let mut acc = [0u16; 3];
    for (o, &(x0, x1)) in sums.iter_mut().zip(xb) {
        let mut s = *o;
        for x in x0..x1 {
            let p = &row[x * 6..x * 6 + 6];
            acc = [
                acc[0].wrapping_add(sample16::<LE>(&p[0..2])),
                acc[1].wrapping_add(sample16::<LE>(&p[2..4])),
                acc[2].wrapping_add(sample16::<LE>(&p[4..6])),
            ];
            s[0] += f(0, acc[0]);
            s[1] += f(1, acc[1]);
            s[2] += f(2, acc[2]);
        }
        *o = s;
    }
}

#[inline(always)]
fn load_px16<const LE: bool, F: Fn(usize, u16) -> f32>(row: &[u8], x: usize, f: &F) -> [f32; 3] {
    let p = &row[x * 6..x * 6 + 6];
    [
        f(0, sample16::<LE>(&p[0..2])),
        f(1, sample16::<LE>(&p[2..4])),
        f(2, sample16::<LE>(&p[4..6])),
    ]
}

/// Box accumulation directly from a 16-bit TIFF row in file byte order.
fn accum16_bytes_row<const LE: bool>(
    row: &[u8],
    sums: &mut [[f32; 3]],
    xb: &[(usize, usize)],
    f: impl Fn(usize, u16) -> f32,
) {
    for (o, &(x0, x1)) in sums.iter_mut().zip(xb) {
        let mut s = *o;
        let mut x = x0;
        while x + 4 <= x1 {
            let (a, b, c, d) = (
                load_px16::<LE, _>(row, x, &f),
                load_px16::<LE, _>(row, x + 1, &f),
                load_px16::<LE, _>(row, x + 2, &f),
                load_px16::<LE, _>(row, x + 3, &f),
            );
            add_px(&mut s, a);
            add_px(&mut s, b);
            add_px(&mut s, c);
            add_px(&mut s, d);
            x += 4;
        }
        while x < x1 {
            add_px(&mut s, load_px16::<LE, _>(row, x, &f));
            x += 1;
        }
        *o = s;
    }
}

/// Convert one TIFF strip row through the lookup table into output box sums.
#[allow(clippy::too_many_arguments)]
pub(super) fn convert_accum_row(
    raw: &[u8],
    sums: &mut [[f32; 3]],
    xb: &[(usize, usize)],
    sample_bytes: usize,
    le: bool,
    lut: &PxLut,
    predictor: u32,
) {
    if sample_bytes == 1 {
        match lut {
            PxLut::Srgb8(l) => {
                if predictor == 1 {
                    accum_row(raw, 3, sums, xb, |_, v| l[v as usize]);
                } else {
                    accum8_pred_row(raw, sums, xb, |_, v| l[v as usize]);
                }
            }
            PxLut::Icc8(l) => {
                if predictor == 1 {
                    accum_row(raw, 3, sums, xb, |c, v| l[c][v as usize]);
                } else {
                    accum8_pred_row(raw, sums, xb, |c, v| l[c][v as usize]);
                }
            }
            _ => unreachable!("8-bit strip with a 16-bit table"),
        }
        return;
    }
    macro_rules! run {
        ($le:literal, $f:expr) => {
            if predictor == 1 {
                accum16_bytes_row::<$le>(raw, sums, xb, $f);
            } else {
                accum16_pred_row::<$le>(raw, sums, xb, $f);
            }
        };
    }
    if le {
        match lut {
            PxLut::Srgb16(l) => run!(true, |_, v: u16| l[v as usize]),
            PxLut::Icc16(l) => run!(true, |c, v: u16| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    } else {
        match lut {
            PxLut::Srgb16(l) => run!(false, |_, v: u16| l[v as usize]),
            PxLut::Icc16(l) => run!(false, |c, v: u16| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    }
}

/// Fused strip decode + downscale for the fast TIFF path. `get_row` returns
/// one raw source row of `w * 3 * sample_bytes` bytes.
pub(super) fn tiff_proxy<'a, F>(
    plan: &Plan,
    get_row: F,
    sample_bytes: usize,
    le: bool,
    lut: &PxLut,
    predictor: u32,
) -> Option<Vec<[f32; 3]>>
where
    F: Fn(usize) -> Option<&'a [u8]> + Sync,
{
    let mut out = vec![[0.0f32; 3]; plan.ow * plan.oh];
    out.par_chunks_mut(plan.ow)
        .enumerate()
        .try_for_each(|(oy, row_out)| -> Result<(), ()> {
            let (y0, y1) = plan.yb[oy];
            for sy in y0..y1 {
                let raw = get_row(sy).ok_or(())?;
                convert_accum_row(raw, row_out, &plan.xb, sample_bytes, le, lut, predictor);
            }
            plan.finish(oy, row_out);
            Ok(())
        })
        .ok()?;
    Some(out)
}

/// Generic row-box accumulation from an image-crate sample buffer.
fn rows_proxy<S: Copy + Send + Sync, F: Fn(usize, S) -> f32 + Sync>(
    raw: &[S],
    w: usize,
    stride: usize,
    plan: &Plan,
    f: F,
) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0f32; 3]; plan.ow * plan.oh];
    out.par_chunks_mut(plan.ow)
        .enumerate()
        .for_each(|(oy, row_out)| {
            let (y0, y1) = plan.yb[oy];
            for sy in y0..y1 {
                let start = sy * w * stride;
                let row = &raw[start..start + w * stride];
                accum_row(row, stride, row_out, &plan.xb, &f);
            }
            plan.finish(oy, row_out);
        });
    out
}

/// Convert an `image` crate bitmap straight to downscaled linear RGB, for the
/// common 8/16-bit RGB(A) layouts. Returns the image back for other layouts so
/// the caller can fall back to the full conversion + downscale.
pub(super) fn bitmap_proxy(
    dynimg: image::DynamicImage,
    trc: Option<&[icc::Curve; 3]>,
    plan: &Plan,
) -> Result<Vec<[f32; 3]>, image::DynamicImage> {
    use image::DynamicImage as D;
    let w = dynimg.width() as usize;
    match (trc, dynimg) {
        (None, D::ImageRgb8(img)) => {
            let l = bitmap::srgb_u8_lut();
            Ok(rows_proxy(img.as_raw(), w, 3, plan, |_, v: u8| {
                l[v as usize]
            }))
        }
        (None, D::ImageRgba8(img)) => {
            let l = bitmap::srgb_u8_lut();
            Ok(rows_proxy(img.as_raw(), w, 4, plan, |_, v: u8| {
                l[v as usize]
            }))
        }
        (None, D::ImageRgb16(img)) => {
            let l = bitmap::srgb_u16_lut();
            Ok(rows_proxy(img.as_raw(), w, 3, plan, |_, v: u16| {
                l[v as usize]
            }))
        }
        (None, D::ImageRgba16(img)) => {
            let l = bitmap::srgb_u16_lut();
            Ok(rows_proxy(img.as_raw(), w, 4, plan, |_, v: u16| {
                l[v as usize]
            }))
        }
        (Some(trc), D::ImageRgb8(img)) => {
            let l = bitmap::trc_table_u8(trc);
            Ok(rows_proxy(img.as_raw(), w, 3, plan, |c, v: u8| {
                l[c][v as usize]
            }))
        }
        (Some(trc), D::ImageRgba8(img)) => {
            let l = bitmap::trc_table_u8(trc);
            Ok(rows_proxy(img.as_raw(), w, 4, plan, |c, v: u8| {
                l[c][v as usize]
            }))
        }
        (Some(trc), D::ImageRgb16(img)) => {
            let l = bitmap::trc_table_u16(trc);
            Ok(rows_proxy(img.as_raw(), w, 3, plan, |c, v: u16| {
                l[c][v as usize]
            }))
        }
        (Some(trc), D::ImageRgba16(img)) => {
            let l = bitmap::trc_table_u16(trc);
            Ok(rows_proxy(img.as_raw(), w, 4, plan, |c, v: u16| {
                l[c][v as usize]
            }))
        }
        (_, other) => Err(other),
    }
}

//! Bitmap conversion: `image`-crate buffers and TIFF strips to linear RGB.

use std::sync::OnceLock;

use super::color;
use super::icc;

/// Decode a `w`×`h` scan's palette of values into linear RGB.
///
/// The 8- and 16-bit RGB(A) variants are converted straight from the sample
/// buffer through a single table lookup per channel; other layouts (grey,
/// float, palette) still go through `into_rgb32f`.
pub(super) fn bitmap_to_linear(
    dynimg: image::DynamicImage,
    trc: Option<&[icc::Curve; 3]>,
) -> Vec<[f32; 3]> {
    use image::DynamicImage as D;
    use rayon::prelude::*;
    match trc {
        None => match dynimg {
            D::ImageRgb8(img) => {
                let lut = srgb_u8_lut();
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            D::ImageRgba8(img) => {
                let lut = srgb_u8_lut();
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            D::ImageRgb16(img) => {
                let lut = srgb_u16_lut();
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            D::ImageRgba16(img) => {
                let lut = srgb_u16_lut();
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            other => {
                let rgb = other.into_rgb32f();
                let dec = color::srgb_decode_lut();
                rgb.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [dec.get(p[0]), dec.get(p[1]), dec.get(p[2])])
                    .collect()
            }
        },
        Some(trc) => match dynimg {
            D::ImageRgb8(img) => {
                let lut = trc_table_u8(trc);
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [0, 1, 2].map(|c| lut[c][p[c] as usize]))
                    .collect()
            }
            D::ImageRgba8(img) => {
                let lut = trc_table_u8(trc);
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| [0, 1, 2].map(|c| lut[c][p[c] as usize]))
                    .collect()
            }
            D::ImageRgb16(img) => {
                let lut = trc_table_u16(trc);
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [0, 1, 2].map(|c| lut[c][p[c] as usize]))
                    .collect()
            }
            D::ImageRgba16(img) => {
                let lut = trc_table_u16(trc);
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| [0, 1, 2].map(|c| lut[c][p[c] as usize]))
                    .collect()
            }
            other => {
                let rgb = other.into_rgb32f();
                let tables = trc_tables(trc);
                rgb.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [0, 1, 2].map(|c| trc_eval(&tables[c], p[c])))
                    .collect()
            }
        },
    }
}

/// Resolution of the per-channel tone tables the profile curves are sampled
/// into (the same 4096-entry table the old per-pixel decoder interpolated).
const TRC_STEPS: usize = 4096;

fn trc_tables(trc: &[icc::Curve; 3]) -> [Vec<f32>; 3] {
    std::array::from_fn(|c| {
        (0..=TRC_STEPS)
            .map(|i| trc[c].eval(i as f64 / TRC_STEPS as f64) as f32)
            .collect()
    })
}

fn trc_eval(table: &[f32], v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0) * TRC_STEPS as f32;
    let i = (x as usize).min(TRC_STEPS - 1);
    table[i] + (table[i + 1] - table[i]) * (x - i as f32)
}

/// 8-bit sRGB → linear, evaluated once.
pub(super) fn srgb_u8_lut() -> &'static [f32; 256] {
    static L: OnceLock<[f32; 256]> = OnceLock::new();
    L.get_or_init(|| {
        let dec = color::srgb_decode_lut();
        std::array::from_fn(|i| dec.get(i as f32 / 255.0))
    })
}

/// 16-bit sRGB → linear, evaluated once (heap-allocated so debug builds don't
/// blow the stack constructing a 256 KB array by value).
pub(super) fn srgb_u16_lut() -> &'static [f32; 65536] {
    static L: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    L.get_or_init(|| {
        let dec = color::srgb_decode_lut();
        let v: Vec<f32> = (0..65536).map(|i| dec.get(i as f32 / 65535.0)).collect();
        v.into_boxed_slice()
            .try_into()
            .expect("65536 entries for u16 LUT")
    })
}

pub(super) fn trc_table_u8(trc: &[icc::Curve; 3]) -> [[f32; 256]; 3] {
    let tables = trc_tables(trc);
    std::array::from_fn(|c| std::array::from_fn(|i| trc_eval(&tables[c], i as f32 / 255.0)))
}

pub(super) fn trc_table_u16(trc: &[icc::Curve; 3]) -> [Vec<f32>; 3] {
    let tables = trc_tables(trc);
    std::array::from_fn(|c| {
        let t = &tables[c];
        (0..65536)
            .map(|i| trc_eval(t, i as f32 / 65535.0))
            .collect()
    })
}

/// One lookup table per channel for the strip decoder.
pub(super) enum PxLut {
    Srgb8(&'static [f32; 256]),
    Srgb16(&'static [f32; 65536]),
    Icc8(Box<[[f32; 256]; 3]>),
    Icc16([Vec<f32>; 3]),
}

/// Read one 16-bit sample from a fixed six-byte pixel in file byte order.
#[inline(always)]
fn sample16<const LE: bool>(b: &[u8; 6], k: usize) -> u16 {
    let x = [b[k], b[k + 1]];
    if LE {
        u16::from_le_bytes(x)
    } else {
        u16::from_be_bytes(x)
    }
}

#[inline(always)]
fn pixel16<const LE: bool>(b: &[u8; 6]) -> [u16; 3] {
    [
        sample16::<LE>(b, 0),
        sample16::<LE>(b, 2),
        sample16::<LE>(b, 4),
    ]
}

/// Convert four pixels per iteration so the twelve table loads are independent
/// and the backend can overlap their latency.
fn convert8(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u8) -> f32) {
    let (px, _) = raw.as_chunks::<3>();
    let (px4, px_rem) = px.as_chunks::<4>();
    let (out4, out_rem) = out.as_chunks_mut::<4>();
    for (p, o) in px4.iter().zip(out4) {
        o[0] = [f(0, p[0][0]), f(1, p[0][1]), f(2, p[0][2])];
        o[1] = [f(0, p[1][0]), f(1, p[1][1]), f(2, p[1][2])];
        o[2] = [f(0, p[2][0]), f(1, p[2][1]), f(2, p[2][2])];
        o[3] = [f(0, p[3][0]), f(1, p[3][1]), f(2, p[3][2])];
    }
    for (p, o) in px_rem.iter().zip(out_rem) {
        *o = [f(0, p[0]), f(1, p[1]), f(2, p[2])];
    }
}

/// The same four-pixel unrolling for 16-bit samples. `LE` is the file's byte
/// order; on a little-endian host the common `true` case is a native load.
fn convert16<const LE: bool>(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u16) -> f32) {
    let (px, _) = raw.as_chunks::<6>();
    let (px4, px_rem) = px.as_chunks::<4>();
    let (out4, out_rem) = out.as_chunks_mut::<4>();
    for (p, o) in px4.iter().zip(out4) {
        let (a, b, c, d) = (
            pixel16::<LE>(&p[0]),
            pixel16::<LE>(&p[1]),
            pixel16::<LE>(&p[2]),
            pixel16::<LE>(&p[3]),
        );
        o[0] = [f(0, a[0]), f(1, a[1]), f(2, a[2])];
        o[1] = [f(0, b[0]), f(1, b[1]), f(2, b[2])];
        o[2] = [f(0, c[0]), f(1, c[1]), f(2, c[2])];
        o[3] = [f(0, d[0]), f(1, d[1]), f(2, d[2])];
    }
    for (p, o) in px_rem.iter().zip(out_rem) {
        let s = pixel16::<LE>(p);
        *o = [f(0, s[0]), f(1, s[1]), f(2, s[2])];
    }
}

/// Fused horizontal predictor undo and 8-bit conversion for one row: each
/// sample is the wrapping sum of itself and its channel predecessor three
/// samples back, looked up straight into the output without a scratch copy.
fn convert8_predictor(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u8) -> f32) {
    let (px, _) = raw.as_chunks::<3>();
    let (px4, px_rem) = px.as_chunks::<4>();
    let (out4, out_rem) = out.as_chunks_mut::<4>();
    let mut acc = [0u8; 3];
    for (p, o) in px4.iter().zip(out4) {
        let mut s = [[0u8; 3]; 4];
        for (j, q) in p.iter().enumerate() {
            acc = [
                acc[0].wrapping_add(q[0]),
                acc[1].wrapping_add(q[1]),
                acc[2].wrapping_add(q[2]),
            ];
            s[j] = acc;
        }
        o[0] = [f(0, s[0][0]), f(1, s[0][1]), f(2, s[0][2])];
        o[1] = [f(0, s[1][0]), f(1, s[1][1]), f(2, s[1][2])];
        o[2] = [f(0, s[2][0]), f(1, s[2][1]), f(2, s[2][2])];
        o[3] = [f(0, s[3][0]), f(1, s[3][1]), f(2, s[3][2])];
    }
    for (p, o) in px_rem.iter().zip(out_rem) {
        acc = [
            acc[0].wrapping_add(p[0]),
            acc[1].wrapping_add(p[1]),
            acc[2].wrapping_add(p[2]),
        ];
        *o = [f(0, acc[0]), f(1, acc[1]), f(2, acc[2])];
    }
}

/// Fused horizontal predictor undo and 16-bit conversion for one row, with
/// exact wrapping sample arithmetic in the file's byte order.
fn convert16_predictor<const LE: bool>(
    raw: &[u8],
    out: &mut [[f32; 3]],
    f: impl Fn(usize, u16) -> f32,
) {
    let (px, _) = raw.as_chunks::<6>();
    let (px4, px_rem) = px.as_chunks::<4>();
    let (out4, out_rem) = out.as_chunks_mut::<4>();
    let mut acc = [0u16; 3];
    for (p, o) in px4.iter().zip(out4) {
        let mut s = [[0u16; 3]; 4];
        for (j, q) in p.iter().enumerate() {
            let v = pixel16::<LE>(q);
            acc = [
                acc[0].wrapping_add(v[0]),
                acc[1].wrapping_add(v[1]),
                acc[2].wrapping_add(v[2]),
            ];
            s[j] = acc;
        }
        o[0] = [f(0, s[0][0]), f(1, s[0][1]), f(2, s[0][2])];
        o[1] = [f(0, s[1][0]), f(1, s[1][1]), f(2, s[1][2])];
        o[2] = [f(0, s[2][0]), f(1, s[2][1]), f(2, s[2][2])];
        o[3] = [f(0, s[3][0]), f(1, s[3][1]), f(2, s[3][2])];
    }
    for (p, o) in px_rem.iter().zip(out_rem) {
        let v = pixel16::<LE>(p);
        acc = [
            acc[0].wrapping_add(v[0]),
            acc[1].wrapping_add(v[1]),
            acc[2].wrapping_add(v[2]),
        ];
        *o = [f(0, acc[0]), f(1, acc[1]), f(2, acc[2])];
    }
}

/// Convert one predictor-free image row through the strip's lookup table.
pub(super) fn convert_row(
    raw: &[u8],
    out: &mut [[f32; 3]],
    sample_bytes: usize,
    le: bool,
    lut: &PxLut,
) {
    if sample_bytes == 1 {
        match lut {
            PxLut::Srgb8(l) => convert8(raw, out, |_, v| l[v as usize]),
            PxLut::Icc8(l) => convert8(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("8-bit strip with a 16-bit table"),
        }
    } else if le {
        match lut {
            PxLut::Srgb16(l) => convert16::<true>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16::<true>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    } else {
        match lut {
            PxLut::Srgb16(l) => convert16::<false>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16::<false>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    }
}

/// Undo horizontal differencing (Predictor 2) and convert one image row
/// in a single pass, without a separate strip buffer or predictor pass.
pub(super) fn convert_predictor_row(
    raw: &[u8],
    out: &mut [[f32; 3]],
    sample_bytes: usize,
    le: bool,
    lut: &PxLut,
) {
    if sample_bytes == 1 {
        match lut {
            PxLut::Srgb8(l) => convert8_predictor(raw, out, |_, v| l[v as usize]),
            PxLut::Icc8(l) => convert8_predictor(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("8-bit strip with a 16-bit table"),
        }
    } else if le {
        match lut {
            PxLut::Srgb16(l) => convert16_predictor::<true>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16_predictor::<true>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    } else {
        match lut {
            PxLut::Srgb16(l) => convert16_predictor::<false>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16_predictor::<false>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    }
}

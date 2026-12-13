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

#[inline]
fn u16_at(raw: &[u8], i: usize, le: bool) -> u16 {
    let b = [raw[i], raw[i + 1]];
    if le {
        u16::from_le_bytes(b)
    } else {
        u16::from_be_bytes(b)
    }
}

/// Convert four pixels per iteration so the twelve table loads are independent
/// and the backend can overlap their latency.
fn convert8(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u8) -> f32) {
    let mut i = 0;
    for (o, r) in out.chunks_exact_mut(4).zip(raw.chunks_exact(12)) {
        let r: &[u8; 12] = r.try_into().unwrap();
        o[0] = [f(0, r[0]), f(1, r[1]), f(2, r[2])];
        o[1] = [f(0, r[3]), f(1, r[4]), f(2, r[5])];
        o[2] = [f(0, r[6]), f(1, r[7]), f(2, r[8])];
        o[3] = [f(0, r[9]), f(1, r[10]), f(2, r[11])];
        i += 4;
    }
    for (k, p) in out[i..].iter_mut().enumerate() {
        let b = (i + k) * 3;
        *p = [f(0, raw[b]), f(1, raw[b + 1]), f(2, raw[b + 2])];
    }
}

/// The same four-pixel unrolling for 16-bit samples. `SWAP` is false when the
/// file is in the host byte order, so the sample load needs no byte swap.
fn convert16<const SWAP: bool>(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u16) -> f32) {
    let mut i = 0;
    for (o, r) in out.chunks_exact_mut(4).zip(raw.chunks_exact(24)) {
        let r: &[u8; 24] = r.try_into().unwrap();
        let s = |k: usize| {
            if SWAP {
                u16::from_ne_bytes([r[k + 1], r[k]])
            } else {
                u16::from_ne_bytes([r[k], r[k + 1]])
            }
        };
        o[0] = [f(0, s(0)), f(1, s(2)), f(2, s(4))];
        o[1] = [f(0, s(6)), f(1, s(8)), f(2, s(10))];
        o[2] = [f(0, s(12)), f(1, s(14)), f(2, s(16))];
        o[3] = [f(0, s(18)), f(1, s(20)), f(2, s(22))];
        i += 4;
    }
    for (k, p) in out[i..].iter_mut().enumerate() {
        let b = (i + k) * 6;
        let s = |k: usize| {
            if SWAP {
                u16::from_ne_bytes([raw[b + k + 1], raw[b + k]])
            } else {
                u16::from_ne_bytes([raw[b + k], raw[b + k + 1]])
            }
        };
        *p = [f(0, s(0)), f(1, s(2)), f(2, s(4))];
    }
}

pub(super) fn convert_strip(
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
    } else if le == cfg!(target_endian = "little") {
        match lut {
            PxLut::Srgb16(l) => convert16::<false>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16::<false>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    } else {
        match lut {
            PxLut::Srgb16(l) => convert16::<true>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16::<true>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    }
}

/// Undo TIFF horizontal differencing (Predictor 2) row by row, in place.
pub(super) fn undo_predictor(buf: &mut [u8], w: usize, rows: usize, sample_bytes: usize, le: bool) {
    let stride = w * 3;
    if sample_bytes == 1 {
        for row in buf[..rows * stride].chunks_exact_mut(stride) {
            for i in 3..stride {
                let v = row[i].wrapping_add(row[i - 3]);
                row[i] = v;
            }
        }
    } else {
        for row in buf[..rows * stride * 2].chunks_exact_mut(stride * 2) {
            for i in 3..stride {
                let (p, q) = (i * 2, (i - 3) * 2);
                let v = u16_at(row, p, le).wrapping_add(u16_at(row, q, le));
                let e = if le { v.to_le_bytes() } else { v.to_be_bytes() };
                row[p] = e[0];
                row[p + 1] = e[1];
            }
        }
    }
}

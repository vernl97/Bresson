//! Writing the exported picture: TIFF tags per format and a JPEG encode.

use std::fs::File;
use std::io::{BufWriter, Seek, Write};
use std::path::Path;

use anyhow::{Context, Result};
use rayon::prelude::*;
use tiff::encoder::{DirectoryEncoder, TiffEncoder, TiffKind, colortype};
use tiff::tags::Tag;

use super::*;

pub(super) mod jpeg;
mod tiff_strips;

/// Samples per pixel of the RGB positive.
const CHANNELS: usize = 3;
/// File buffer: the strips of a 16 MP 16-bit TIFF are ~90 MB, so the default
/// 8 KiB would cost thousands of write syscalls.
const WRITE_BYTES: usize = 1 << 20;

#[allow(clippy::too_many_arguments)]
pub fn write_tiff(
    path: &Path,
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    sixteen: bool,
    zip: bool,
    icc: &[u8],
    meta: &FilmMetadata,
    info: &decode::SourceInfo,
) -> Result<()> {
    let make = if meta.camera_make.is_empty() {
        info.make.clone()
    } else {
        meta.camera_make.clone()
    };
    let model = if meta.camera_model.is_empty() {
        info.model.clone()
    } else {
        meta.camera_model.clone()
    };
    let desc = description(meta);
    // ZIP: the strips are quantized and deflated on the rayon pool
    // (tiff_strips), which is most of a 16 MP export's file-writing time. The
    // samples go straight from the frame into the strips, so no whole-frame
    // `u16` (92 MB) or `u8` (46 MB) buffer exists.
    if zip {
        return tiff_strips::write_pixels_file(path, w, h, px, sixteen, icc, &make, &model, &desc);
    }
    let f = BufWriter::with_capacity(
        WRITE_BYTES,
        File::create(path).with_context(|| format!("create {}", path.display()))?,
    );
    let mut enc = TiffEncoder::new(f)?;
    let meta_tags = (icc, make.as_str(), model.as_str(), desc.as_str());
    macro_rules! write_img {
        ($ct:ty, $sample:ty, $quant:ident) => {{
            let mut img = enc.new_image::<$ct>(w as u32, h as u32)?;
            write_meta_tags(img.encoder(), meta_tags)?;
            // Quantize a batch of strips in parallel into reusable buffers,
            // then stream them to the encoder strip by strip: no whole-frame
            // `u16` (92 MB) or `u8` (46 MB) buffer is ever allocated.
            let total = px.len() * CHANNELS;
            let strip = img.next_strip_sample_count() as usize;
            debug_assert!(strip > 0);
            let strips = total.div_ceil(strip);
            let batch = rayon::current_num_threads().max(1).min(strips);
            let mut bufs: Vec<Vec<$sample>> = vec![vec![0; strip.min(total)]; batch];
            let mut strip_idx = 0;
            while strip_idx < strips {
                let n = batch.min(strips - strip_idx);
                let base = strip_idx * strip;
                bufs[..n].par_iter_mut().enumerate().for_each(|(j, buf)| {
                    let off = base + j * strip;
                    let len = strip.min(total - off);
                    let p0 = off / CHANNELS;
                    $quant(&px[p0..p0 + len / CHANNELS], &mut buf[..len]);
                });
                for (j, buf) in bufs[..n].iter().enumerate() {
                    let len = strip.min(total - (base + j * strip));
                    img.write_strip(&buf[..len])?;
                }
                strip_idx += n;
            }
            img.finish()?;
            Ok::<(), anyhow::Error>(())
        }};
    }
    if sixteen {
        write_img!(colortype::RGB16, u16, quantize_u16_slice)?;
    } else {
        write_img!(colortype::RGB8, u8, quantize_u8_slice)?;
    }
    Ok(())
}

/// Write the ICC and film tags shared by both sample depths.
fn write_meta_tags<W: Write + Seek, K: TiffKind>(
    d: &mut DirectoryEncoder<'_, W, K>,
    (icc, make, model, desc): (&[u8], &str, &str, &str),
) -> Result<()> {
    d.write_tag(Tag::IccProfile, icc)?;
    d.write_tag(Tag::Software, SOFTWARE)?;
    if !make.is_empty() {
        d.write_tag(Tag::Make, make)?;
    }
    if !model.is_empty() {
        d.write_tag(Tag::Model, model)?;
    }
    if !desc.is_empty() {
        d.write_tag(Tag::ImageDescription, desc)?;
    }
    Ok(())
}

/// `(v.clamp(0.0, 1.0) * 65535.0).round() as u16`, the reference the NEON
/// path is checked against.
#[inline]
fn scalar_u16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// `(v.clamp(0.0, 1.0) * 255.0).round() as u8`, the reference the NEON path
/// is checked against.
#[inline]
fn scalar_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Quantize `px` into 16-bit samples, eight at a time on NEON. Every sample is
/// bit for bit [`scalar_u16`]'s value: the clamp is the same saturating pair
/// (a NaN clamps to `0`, as `NaN as u16` does) and `vcvtaq_u32_f32` rounds
/// ties away from zero exactly like `f32::round`.
pub(super) fn quantize_u16_slice(px: &[[f32; 3]], out: &mut [u16]) {
    let n = (px.len() * CHANNELS).min(out.len());
    let src = &bytemuck::cast_slice::<[f32; 3], f32>(px)[..n];
    let out = &mut out[..n];
    #[cfg(target_arch = "aarch64")]
    let i = {
        use std::arch::aarch64::*;
        // SAFETY: `i + 8 <= n`, so each step loads eight `f32` from `src` and
        // stores eight `u16` into `out`, both of which hold that many.
        unsafe {
            let scale = vdupq_n_f32(65535.0);
            let zero = vdupq_n_f32(0.0);
            let one = vdupq_n_f32(1.0);
            let mut i = 0;
            while i + 8 <= n {
                let p = src.as_ptr().add(i);
                let a = vmulq_f32(vminq_f32(vmaxq_f32(vld1q_f32(p), zero), one), scale);
                let b = vmulq_f32(vminq_f32(vmaxq_f32(vld1q_f32(p.add(4)), zero), one), scale);
                let q = vcombine_u16(vqmovn_u32(vcvtaq_u32_f32(a)), vqmovn_u32(vcvtaq_u32_f32(b)));
                vst1q_u16(out.as_mut_ptr().add(i), q);
                i += 8;
            }
            i
        }
    };
    #[cfg(not(target_arch = "aarch64"))]
    let i = 0;
    for (o, &v) in out[i..].iter_mut().zip(&src[i..]) {
        *o = scalar_u16(v);
    }
}

/// Quantize `px` into 8-bit samples, sixteen at a time on NEON, bit for bit
/// [`scalar_u8`]'s value.
pub(super) fn quantize_u8_slice(px: &[[f32; 3]], out: &mut [u8]) {
    let n = (px.len() * CHANNELS).min(out.len());
    let src = &bytemuck::cast_slice::<[f32; 3], f32>(px)[..n];
    let out = &mut out[..n];
    #[cfg(target_arch = "aarch64")]
    let i = {
        use std::arch::aarch64::*;
        // SAFETY: `i + 16 <= n`, so each step loads sixteen `f32` from `src`
        // and stores sixteen `u8` into `out`, both of which hold that many.
        unsafe {
            let scale = vdupq_n_f32(255.0);
            let zero = vdupq_n_f32(0.0);
            let one = vdupq_n_f32(1.0);
            let mut i = 0;
            while i + 16 <= n {
                let p = src.as_ptr().add(i);
                let clamp =
                    |p: *const f32| vmulq_f32(vminq_f32(vmaxq_f32(vld1q_f32(p), zero), one), scale);
                let lo = vcombine_u16(
                    vqmovn_u32(vcvtaq_u32_f32(clamp(p))),
                    vqmovn_u32(vcvtaq_u32_f32(clamp(p.add(4)))),
                );
                let hi = vcombine_u16(
                    vqmovn_u32(vcvtaq_u32_f32(clamp(p.add(8)))),
                    vqmovn_u32(vcvtaq_u32_f32(clamp(p.add(12)))),
                );
                let q = vcombine_u8(vqmovn_u16(lo), vqmovn_u16(hi));
                vst1q_u8(out.as_mut_ptr().add(i), q);
                i += 16;
            }
            i
        }
    };
    #[cfg(not(target_arch = "aarch64"))]
    let i = 0;
    for (o, &v) in out[i..].iter_mut().zip(&src[i..]) {
        *o = scalar_u8(v);
    }
}

/// The encoded JPEG of encoded output pixels, with ICC and EXIF. The samples
/// are quantized inside each parallel strip, so no whole-frame buffer exists.
pub(super) fn encode_jpeg(
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    jpeg::encode_pixels(w, h, px, quality.clamp(1, 100), icc, meta)
}

#[cfg(test)]
mod tests;

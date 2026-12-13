//! Writing the exported picture: TIFF tags per format and a JPEG encode.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use anyhow::{Context, Result};
use rayon::prelude::*;
use tiff::encoder::{TiffEncoder, colortype};
use tiff::tags::Tag;

use super::*;

pub(super) mod jpeg;
mod tiff_strips;

/// Samples per pixel of the RGB positive.
const CHANNELS: usize = 3;
/// File buffer: the strips of a 16 MP 16-bit TIFF are ~90 MB, so the default
/// 8 KiB would cost thousands of write syscalls.
const WRITE_BYTES: usize = 1 << 20;
/// Pixels per quantization chunk: 24 KiB of floats in, 8 KiB of samples out,
/// so a chunk stays in L1d while it is converted.
const QUANT_PX: usize = 8192;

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
    macro_rules! write_img {
        ($ct:ty, $data:expr) => {{
            let mut img = enc.new_image::<$ct>(w as u32, h as u32)?;
            let d = img.encoder();
            d.write_tag(Tag::IccProfile, icc)?;
            d.write_tag(Tag::Software, SOFTWARE)?;
            if !make.is_empty() {
                d.write_tag(Tag::Make, make.as_str())?;
            }
            if !model.is_empty() {
                d.write_tag(Tag::Model, model.as_str())?;
            }
            if !desc.is_empty() {
                d.write_tag(Tag::ImageDescription, desc.as_str())?;
            }
            img.write_data(&$data)?;
        }};
    }
    if sixteen {
        let data = quantize_u16(px);
        write_img!(colortype::RGB16, data);
    } else {
        let data = quantize_u8(px);
        write_img!(colortype::RGB8, data);
    }
    Ok(())
}

/// The frame as 16-bit samples: `(v.clamp(0, 1) * 65535).round()`.
fn quantize_u16(px: &[[f32; 3]]) -> Vec<u16> {
    // `vec![0; n]` is one calloc: the kernel hands out zero pages lazily and
    // every sample is then written, so there is no separate zeroing pass.
    let mut data = vec![0u16; px.len() * CHANNELS];
    data.par_chunks_mut(QUANT_PX * CHANNELS)
        .zip(px.par_chunks(QUANT_PX))
        .for_each(|(d, p)| quantize_u16_slice(p, d));
    data
}

/// The frame as 8-bit samples: `(v.clamp(0, 1) * 255).round()`.
fn quantize_u8(px: &[[f32; 3]]) -> Vec<u8> {
    let mut data = vec![0u8; px.len() * CHANNELS];
    data.par_chunks_mut(QUANT_PX * CHANNELS)
        .zip(px.par_chunks(QUANT_PX))
        .for_each(|(d, p)| quantize_u8_slice(p, d));
    data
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
mod tests {
    use super::*;

    /// The scalar form the export stores, the reference a sample must match.
    fn reference(v: f32, scale: f32) -> u32 {
        (v.clamp(0.0, 1.0) * scale).round() as u32
    }

    /// Every value a tie could land on (each half-way boundary of both widths),
    /// the specials (clamping, NaN, infinities, `-0.0`) and a deterministic
    /// sweep of the whole bit space, subnormals and huge magnitudes included.
    fn boundary_values() -> Vec<f32> {
        let mut v: Vec<f32> = (0..=u16::MAX as u32)
            .map(|k| (k as f32 + 0.5) / 65535.0)
            .collect();
        v.extend((0..=u8::MAX as u32).map(|k| (k as f32 + 0.5) / 255.0));
        v.extend([
            f32::NAN,
            -f32::NAN,
            -0.0,
            0.0,
            -1.0,
            1.0,
            2.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MIN_POSITIVE,
            f32::MIN,
            f32::MAX,
            0.5 / 255.0,
            1.5 / 255.0,
        ]);
        let mut s = 0x243f_6a88_85a3_08d3u64;
        for _ in 0..100_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            v.push(f32::from_bits((s >> 32) as u32));
        }
        v
    }

    /// `vals` packed into pixels, the odd tail padded with a mid grey.
    fn pixels(vals: &[f32]) -> Vec<[f32; 3]> {
        vals.chunks(3)
            .map(|c| [c[0], *c.get(1).unwrap_or(&0.5), *c.get(2).unwrap_or(&0.5)])
            .collect()
    }

    /// The vector paths give the scalar reference's sample for every float.
    #[test]
    fn quantization_is_bit_exact() {
        let px = pixels(&boundary_values());
        let mut wide = vec![0u16; px.len() * CHANNELS];
        let mut narrow = vec![0u8; px.len() * CHANNELS];
        quantize_u16_slice(&px, &mut wide);
        quantize_u8_slice(&px, &mut narrow);
        for (i, p) in px.iter().enumerate() {
            for (c, &v) in p.iter().enumerate() {
                let at = i * CHANNELS + c;
                assert_eq!(
                    u32::from(wide[at]),
                    reference(v, 65535.0),
                    "16-bit sample of {v:e} ({:#010x})",
                    v.to_bits()
                );
                assert_eq!(
                    u32::from(narrow[at]),
                    reference(v, 255.0),
                    "8-bit sample of {v:e} ({:#010x})",
                    v.to_bits()
                );
            }
        }
    }

    /// Every length of the vector tail (0..=36 samples, all remainders of the
    /// 8- and 16-wide loops) matches the reference.
    #[test]
    fn quantization_tails_match_the_reference() {
        for len in 0..=36usize {
            let px = pixels(
                &(0..len)
                    .map(|i| (i as u32 * 1817 + 7) as f32 / 65535.0)
                    .collect::<Vec<_>>(),
            );
            let mut wide = vec![0u16; px.len() * CHANNELS];
            let mut narrow = vec![0u8; px.len() * CHANNELS];
            quantize_u16_slice(&px, &mut wide);
            quantize_u8_slice(&px, &mut narrow);
            let flat: Vec<f32> = px.iter().flatten().copied().collect();
            for (&v, (&a, &b)) in flat.iter().zip(wide.iter().zip(&narrow)) {
                assert_eq!(u32::from(a), reference(v, 65535.0), "{len}: {v}");
                assert_eq!(u32::from(b), reference(v, 255.0), "{len}: {v}");
            }
        }
    }
}

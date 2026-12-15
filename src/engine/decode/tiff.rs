//! Fast TIFF loading: scanner strips decoded directly, bypassing `image`.

use anyhow::Result;

use super::bitmap::{
    PxLut, convert_predictor_row, convert_row, srgb_u8_lut, srgb_u16_lut, trc_table_u8,
    trc_table_u16,
};
use super::proxy::{Plan, tiff_proxy};
use super::proxy_deflate::deflate_proxy;
use super::{SourceImage, SourceInfo, color, icc};

/// Decode the common scanner TIFF directly: chunky 8/16-bit RGB strips,
/// uncompressed or Deflate, optional horizontal predictor. Returns `None` for
/// anything it does not fully understand, so the caller can use `image`.
pub(super) fn try_load_tiff_fast(
    bytes: &[u8],
    max_long_edge: Option<usize>,
) -> Option<Result<SourceImage>> {
    use rayon::prelude::*;
    use std::io::Read;
    use tiff::tags::Tag;
    let le = match bytes.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return None,
    };
    let mut dec = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (uw, uh) = dec.dimensions().ok()?;
    let (w, h) = (uw as usize, uh as usize);
    if w == 0 || h == 0 {
        return None;
    }
    if dec
        .find_tag_unsigned::<u32>(Tag::PhotometricInterpretation)
        .ok()?
        != Some(2)
    {
        return None;
    }
    if dec.find_tag_unsigned::<u32>(Tag::SamplesPerPixel).ok()? != Some(3) {
        return None;
    }
    match dec
        .find_tag_unsigned::<u32>(Tag::PlanarConfiguration)
        .ok()?
    {
        None | Some(1) => {}
        _ => return None,
    }
    let bps = dec
        .find_tag_unsigned_vec::<u32>(Tag::BitsPerSample)
        .ok()??;
    let sample_bytes = match bps.as_slice() {
        [8, 8, 8] => 1usize,
        [16, 16, 16] => 2,
        _ => return None,
    };
    if let Some(formats) = dec.find_tag_unsigned_vec::<u32>(Tag::SampleFormat).ok()?
        && formats.iter().any(|f| *f != 1)
    {
        return None;
    }
    let compression = dec
        .find_tag_unsigned::<u32>(Tag::Compression)
        .ok()?
        .unwrap_or(1);
    if !matches!(compression, 1 | 8 | 32946) {
        return None;
    }
    let predictor = dec
        .find_tag_unsigned::<u32>(Tag::Predictor)
        .ok()?
        .unwrap_or(1);
    if !matches!(predictor, 1 | 2) {
        return None;
    }
    if dec.find_tag(Tag::TileWidth).ok()?.is_some() {
        return None;
    }
    let offsets = dec.find_tag_unsigned_vec::<u64>(Tag::StripOffsets).ok()??;
    let counts = dec
        .find_tag_unsigned_vec::<u64>(Tag::StripByteCounts)
        .ok()??;
    if offsets.is_empty() || offsets.len() != counts.len() {
        return None;
    }
    let rows_per_strip = dec
        .find_tag_unsigned::<usize>(Tag::RowsPerStrip)
        .ok()?
        .unwrap_or(h)
        .clamp(1, h);
    if offsets.len() != h.div_ceil(rows_per_strip) {
        return None;
    }
    for (&off, &cnt) in offsets.iter().zip(&counts) {
        if off
            .checked_add(cnt)
            .is_none_or(|end| end > bytes.len() as u64)
        {
            return None;
        }
    }
    let profile = dec
        .get_tag_u8_vec(Tag::IccProfile)
        .ok()
        .and_then(|b| icc::parse(&b));
    // Reuse the decoder's parsed IFD instead of probing the file again.
    let software = dec
        .find_tag(Tag::Software)
        .ok()
        .flatten()
        .and_then(|v| v.into_string().ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let srgb = color::rgb_to_rgb(&color::SRGB, &color::MELISSA);
    let to_mel = match &profile {
        Some(p) if !p.is_srgb_primaries() => p.to_melissa(),
        _ => srgb,
    };
    let trc = profile.filter(|p| !p.is_srgb_trc()).map(|p| p.trc);
    let lut = match (&trc, sample_bytes) {
        (None, 1) => PxLut::Srgb8(srgb_u8_lut()),
        (None, _) => PxLut::Srgb16(srgb_u16_lut()),
        (Some(t), 1) => PxLut::Icc8(Box::new(trc_table_u8(t))),
        (Some(t), _) => PxLut::Icc16(trc_table_u16(t)),
    };
    let row_bytes = w * 3 * sample_bytes;
    let plan = max_long_edge.and_then(|m| Plan::new(w, h, m));
    let (out_w, out_h, data) = if let Some(plan) = plan {
        // Proxy: fuse conversion with the box average and never allocate the
        // full-resolution float frame.
        let data = if compression == 1 {
            for (si, &cnt) in counts.iter().enumerate() {
                let rows = rows_per_strip.min(h - si * rows_per_strip);
                if cnt < (rows * row_bytes) as u64 {
                    return None;
                }
            }
            tiff_proxy(
                &plan,
                |r| {
                    let si = r / rows_per_strip;
                    let off = offsets[si] as usize + (r - si * rows_per_strip) * row_bytes;
                    bytes.get(off..off + row_bytes)
                },
                sample_bytes,
                le,
                &lut,
                predictor,
            )?
        } else {
            deflate_proxy(
                &plan,
                h,
                bytes,
                &offsets,
                &counts,
                rows_per_strip,
                row_bytes,
                sample_bytes,
                le,
                &lut,
                predictor,
            )?
        };
        (plan.ow, plan.oh, data)
    } else {
        let mut data = vec![[0.0f32; 3]; w * h];
        if compression == 1 {
            for (si, &cnt) in counts.iter().enumerate() {
                let rows = rows_per_strip.min(h - si * rows_per_strip);
                if cnt < (rows * row_bytes) as u64 {
                    return None;
                }
            }
            let res =
                data.par_chunks_mut(w)
                    .enumerate()
                    .try_for_each(|(r, out)| -> Result<(), ()> {
                        let si = r / rows_per_strip;
                        let off = offsets[si] as usize + (r - si * rows_per_strip) * row_bytes;
                        let raw = bytes.get(off..off + row_bytes).ok_or(())?;
                        if predictor == 1 {
                            convert_row(raw, out, sample_bytes, le, &lut);
                        } else {
                            convert_predictor_row(raw, out, sample_bytes, le, &lut);
                        }
                        Ok(())
                    });
            if res.is_err() {
                return None;
            }
        } else {
            let par_rows = offsets.len() < rayon::current_num_threads() * 2;
            let res = data
                .par_chunks_mut(rows_per_strip * w)
                .enumerate()
                .try_for_each_init(Vec::<u8>::new, |buf, (si, out)| -> Result<(), ()> {
                    let off = offsets[si] as usize;
                    let cnt = counts[si] as usize;
                    let rows = out.len() / w;
                    let expected = rows * row_bytes;
                    buf.clear();
                    buf.resize(expected, 0);
                    let mut z =
                        flate2::read::ZlibDecoder::new(bytes.get(off..off + cnt).ok_or(())?);
                    z.read_exact(buf.as_mut_slice()).map_err(|_| ())?;
                    convert_strip_rows(
                        buf.as_slice(),
                        out,
                        w,
                        row_bytes,
                        sample_bytes,
                        le,
                        &lut,
                        predictor,
                        par_rows,
                    );
                    Ok(())
                });
            if res.is_err() {
                return None;
            }
        }
        (w, h, data)
    };
    Some(Ok(SourceImage {
        width: out_w,
        height: out_h,
        data,
        to_melissa: color::to_f32(&to_mel),
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: SourceInfo {
            make: String::new(),
            model: String::new(),
            full_width: w,
            full_height: h,
            exposure: None,
            linear_raw: false,
            software,
            icc_trc: trc.is_some(),
        },
    }))
}

/// Convert a decompressed strip's rows, optionally spreading them over the
/// rayon pool when there are too few strips to keep every thread busy.
#[allow(clippy::too_many_arguments)]
fn convert_strip_rows(
    raw: &[u8],
    out: &mut [[f32; 3]],
    w: usize,
    row_bytes: usize,
    sample_bytes: usize,
    le: bool,
    lut: &PxLut,
    predictor: u32,
    parallel: bool,
) {
    use rayon::prelude::*;
    let one = |r: &[u8], o: &mut [[f32; 3]]| {
        if predictor == 1 {
            convert_row(r, o, sample_bytes, le, lut);
        } else {
            convert_predictor_row(r, o, sample_bytes, le, lut);
        }
    };
    if parallel {
        raw.par_chunks_exact(row_bytes)
            .zip(out.par_chunks_mut(w))
            .for_each(|(r, o)| one(r, o));
    } else {
        raw.chunks_exact(row_bytes)
            .zip(out.chunks_exact_mut(w))
            .for_each(|(r, o)| one(r, o));
    }
}

/// The Software tag (305) of a TIFF-based file's first IFD.
pub(super) fn tiff_software<R: std::io::Read + std::io::Seek>(f: &mut R) -> Option<String> {
    use std::io::SeekFrom;
    let mut head = [0u8; 8];
    f.read_exact(&mut head).ok()?;
    let le = match &head[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let u16_at = |b: &[u8]| {
        if le {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        }
    };
    let u32_at = |b: &[u8]| {
        let a = [b[0], b[1], b[2], b[3]];
        if le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        }
    };
    f.seek(SeekFrom::Start(u32_at(&head[4..]) as u64)).ok()?;
    let mut n = [0u8; 2];
    f.read_exact(&mut n).ok()?;
    let mut entries = vec![0u8; u16_at(&n) as usize * 12];
    f.read_exact(&mut entries).ok()?;
    let e = entries
        .chunks_exact(12)
        .find(|e| u16_at(e) == 305 && u16_at(&e[2..]) == 2)?;
    let count = u32_at(&e[4..]) as usize;
    let mut s = if count <= 4 {
        e[8..8 + count].to_vec()
    } else {
        f.seek(SeekFrom::Start(u32_at(&e[8..]) as u64)).ok()?;
        let mut s = vec![0u8; count.min(256)];
        f.read_exact(&mut s).ok()?;
        s
    };
    s.retain(|&c| c != 0);
    Some(String::from_utf8_lossy(&s).trim().to_string())
}

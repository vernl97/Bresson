//! Fast TIFF loading: scanner strips decoded directly, bypassing `image`.

use anyhow::Result;

use super::bitmap::{
    PxLut, convert_strip, srgb_u8_lut, srgb_u16_lut, trc_table_u8, trc_table_u16, undo_predictor,
};
use super::{SourceImage, SourceInfo, color, icc};

/// Decode the common scanner TIFF directly: chunky 8/16-bit RGB strips,
/// uncompressed or Deflate, optional horizontal predictor. Returns `None` for
/// anything it does not fully understand, so the caller can use `image`.
pub(super) fn try_load_tiff_fast(bytes: &[u8]) -> Option<Result<SourceImage>> {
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
    let mut data = vec![[0.0f32; 3]; w * h];
    let res = data
        .par_chunks_mut(rows_per_strip * w)
        .enumerate()
        .try_for_each_init(Vec::<u8>::new, |buf, (si, out)| -> Result<(), ()> {
            let off = offsets[si] as usize;
            let cnt = counts[si] as usize;
            let rows = out.len() / w;
            let expected = rows * row_bytes;
            if compression == 1 && cnt < expected {
                return Err(());
            }
            if compression == 1 && predictor == 1 {
                let raw = bytes.get(off..off + expected).ok_or(())?;
                convert_strip(raw, out, sample_bytes, le, &lut);
                return Ok(());
            }
            if compression == 1 {
                buf.clear();
                buf.extend_from_slice(bytes.get(off..off + expected).ok_or(())?);
            } else {
                buf.clear();
                buf.resize(expected, 0);
                let mut z = flate2::read::ZlibDecoder::new(bytes.get(off..off + cnt).ok_or(())?);
                z.read_exact(buf.as_mut_slice()).map_err(|_| ())?;
            }
            if predictor == 2 {
                undo_predictor(buf.as_mut_slice(), w, rows, sample_bytes, le);
            }
            convert_strip(buf.as_slice(), out, sample_bytes, le, &lut);
            Ok(())
        });
    if res.is_err() {
        return None;
    }
    Some(Ok(SourceImage {
        width: w,
        height: h,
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
            software: tiff_software(&mut std::io::Cursor::new(bytes)).unwrap_or_default(),
            icc_trc: trc.is_some(),
        },
    }))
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

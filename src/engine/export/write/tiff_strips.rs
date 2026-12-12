//! Deflate-compressed TIFF writing with the strips compressed in parallel.
//!
//! The `tiff` crate's `ImageEncoder` compresses every strip on the calling
//! thread, which dominates a 16-bit export of a 16 MP frame. A TIFF is just a
//! header, a run of independent zlib streams and one IFD, so here the strips
//! are deflated in parallel on the rayon pool and the file is then written with
//! the crate's low-level `DirectoryEncoder`, reproducing the tag set of the
//! `ImageEncoder` path exactly (Compression = 8, Predictor = 1, no
//! PlanarConfiguration).

use std::fs::File;
use std::io::{BufWriter, Seek, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use flate2::Compression as FlateLevel;
use flate2::write::ZlibEncoder;
use rayon::prelude::*;
use tiff::encoder::{Rational, TiffEncoder};
use tiff::tags::{
    CompressionMethod, PhotometricInterpretation, Predictor, ResolutionUnit, SampleFormat, Tag,
};

use crate::engine::export::SOFTWARE;

/// Uncompressed bytes per strip. Small enough that a 16 MP frame has hundreds
/// of strips to spread over the pool, large enough that each one dwarfs the
/// 32 KiB deflate window (so the ratio stays close to compress-whole-frame).
const STRIP_BYTES: usize = 256 * 1024;
/// The `tiff` crate's `DeflateLevel::Balanced`, which the export used before.
const LEVEL: u32 = 6;
/// Samples per pixel of the RGB positive.
const CHANNELS: usize = 3;

/// Write `samples` (`w * h * CHANNELS` samples of `bits` bits, native endian)
/// to `path` as a standard TIFF with Adobe Deflate strips, plus the ICC and
/// film tags the export has always written.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_file(
    path: &Path,
    w: usize,
    h: usize,
    samples: &[u8],
    bits: u16,
    icc: &[u8],
    make: &str,
    model: &str,
    desc: &str,
) -> Result<()> {
    let f =
        BufWriter::new(File::create(path).with_context(|| format!("create {}", path.display()))?);
    write(f, w, h, samples, bits, icc, make, model, desc)
        .with_context(|| format!("write {}", path.display()))
}

/// `write_file` on any seekable sink (the tests encode into memory).
#[allow(clippy::too_many_arguments)]
fn write<W: Write + Seek>(
    out: W,
    w: usize,
    h: usize,
    samples: &[u8],
    bits: u16,
    icc: &[u8],
    make: &str,
    model: &str,
    desc: &str,
) -> Result<()> {
    if w == 0 || h == 0 {
        bail!("cannot write a {w}x{h} image");
    }
    if bits != 8 && bits != 16 {
        bail!("unsupported sample depth {bits}");
    }
    let bytes_per_px = CHANNELS * usize::from(bits / 8);
    let expected = w
        .checked_mul(h)
        .and_then(|px| px.checked_mul(bytes_per_px))
        .context("image too large")?;
    if samples.len() != expected {
        bail!(
            "{} sample bytes for a {w}x{h}x{bits}-bit image, expected {expected}",
            samples.len()
        );
    }

    let (rows_per_strip, strips) = compress_strips(w, h, samples, bytes_per_px)?;

    let mut enc = TiffEncoder::new(out)?;
    let mut dir = enc.image_directory()?;
    // Strip data first: one contiguous run, then the tag values and the IFD.
    let mut offsets = Vec::with_capacity(strips.len());
    let mut counts = Vec::with_capacity(strips.len());
    for strip in &strips {
        offsets.push(u32::try_from(dir.write_data(strip.as_slice())?)?);
        counts.push(u32::try_from(strip.len())?);
    }
    dir.write_tag(Tag::ImageWidth, u32::try_from(w)?)?;
    dir.write_tag(Tag::ImageLength, u32::try_from(h)?)?;
    dir.write_tag(Tag::BitsPerSample, [bits; CHANNELS])?;
    dir.write_tag(Tag::Compression, CompressionMethod::Deflate)?;
    dir.write_tag(
        Tag::PhotometricInterpretation,
        PhotometricInterpretation::RGB,
    )?;
    dir.write_tag(Tag::SamplesPerPixel, u16::try_from(CHANNELS)?)?;
    dir.write_tag(Tag::RowsPerStrip, u32::try_from(rows_per_strip)?)?;
    dir.write_tag(Tag::StripOffsets, offsets.as_slice())?;
    dir.write_tag(Tag::StripByteCounts, counts.as_slice())?;
    dir.write_tag(Tag::XResolution, Rational { n: 1, d: 1 })?;
    dir.write_tag(Tag::YResolution, Rational { n: 1, d: 1 })?;
    dir.write_tag(Tag::ResolutionUnit, ResolutionUnit::None)?;
    dir.write_tag(Tag::Predictor, Predictor::None)?;
    dir.write_tag(Tag::SampleFormat, [SampleFormat::Uint; CHANNELS])?;
    dir.write_tag(Tag::IccProfile, icc)?;
    dir.write_tag(Tag::Software, SOFTWARE)?;
    if !make.is_empty() {
        dir.write_tag(Tag::Make, make)?;
    }
    if !model.is_empty() {
        dir.write_tag(Tag::Model, model)?;
    }
    if !desc.is_empty() {
        dir.write_tag(Tag::ImageDescription, desc)?;
    }
    dir.finish()?;
    Ok(())
}

/// Deflate each strip of whole rows in parallel. Returns the `RowsPerStrip`
/// tag value and the zlib streams in file order.
fn compress_strips(
    w: usize,
    h: usize,
    samples: &[u8],
    bytes_per_px: usize,
) -> Result<(usize, Vec<Vec<u8>>)> {
    let row_bytes = w * bytes_per_px;
    let rows_per_strip = (STRIP_BYTES / row_bytes).clamp(1, h);
    let strip_bytes = row_bytes * rows_per_strip;
    // Every strip boundary is a row boundary, so the last chunk is the last strip.
    let strips = samples
        .par_chunks(strip_bytes)
        .map(deflate)
        .collect::<std::io::Result<Vec<_>>>()?;
    Ok((rows_per_strip, strips))
}

/// One strip as a zlib stream (TIFF Compression = 8, Adobe Deflate).
fn deflate(raw: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = ZlibEncoder::new(
        Vec::with_capacity(raw.len() / 2 + 64),
        FlateLevel::new(LEVEL),
    );
    z.write_all(raw)?;
    z.finish()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use tiff::decoder::Decoder;

    use super::*;

    const ICC: &[u8] = b"an ICC profile stands here, honestly";
    const MAKE: &str = "Leica";
    const MODEL: &str = "M6";
    const DESC: &str = "Film: Portra 400";

    /// A deterministic ramp whose values use the full sample range.
    fn samples(w: usize, h: usize, bits: u16) -> Vec<u8> {
        let mask = (1u32 << bits) - 1;
        let mut v = Vec::with_capacity(w * h * 3 * usize::from(bits / 8));
        for i in 0..w * h * 3 {
            let value = (i as u32 * 37 + 11) & mask;
            if bits == 8 {
                v.push(value as u8);
            } else {
                v.extend_from_slice(&(value as u16).to_ne_bytes());
            }
        }
        v
    }

    fn encoded(w: usize, h: usize, bits: u16) -> Vec<u8> {
        let data = samples(w, h, bits);
        let mut out = Cursor::new(Vec::new());
        write(&mut out, w, h, &data, bits, ICC, MAKE, MODEL, DESC).unwrap();
        out.into_inner()
    }

    fn round_trip(w: usize, h: usize, bits: u16) {
        let data = samples(w, h, bits);
        let bytes = encoded(w, h, bits);
        let mut dec = Decoder::new(Cursor::new(bytes)).unwrap();
        assert_eq!(dec.dimensions().unwrap(), (w as u32, h as u32));

        // The tag set of the former `ImageEncoder` path.
        assert_eq!(dec.get_tag_u32(Tag::ImageWidth).unwrap(), w as u32);
        assert_eq!(dec.get_tag_u32(Tag::ImageLength).unwrap(), h as u32);
        let short = |v: tiff::decoder::ifd::Value| v.into_u16().unwrap();
        assert_eq!(short(dec.get_tag(Tag::Compression).unwrap()), 8);
        assert_eq!(short(dec.get_tag(Tag::Predictor).unwrap()), 1);
        assert_eq!(
            short(dec.get_tag(Tag::PhotometricInterpretation).unwrap()),
            2
        );
        assert_eq!(short(dec.get_tag(Tag::SamplesPerPixel).unwrap()), 3);
        assert_eq!(
            dec.get_tag_u16_vec(Tag::BitsPerSample).unwrap(),
            vec![bits; 3]
        );
        assert_eq!(dec.get_tag_u16_vec(Tag::SampleFormat).unwrap(), vec![1; 3]);
        let rows_per_strip = dec.get_tag_u32(Tag::RowsPerStrip).unwrap() as usize;
        assert!((1..=h).contains(&rows_per_strip));
        let counts = dec.get_tag_u32_vec(Tag::StripByteCounts).unwrap();
        assert_eq!(counts.len(), h.div_ceil(rows_per_strip));

        assert_eq!(dec.get_tag_ascii_string(Tag::Software).unwrap(), SOFTWARE);
        assert_eq!(dec.get_tag_ascii_string(Tag::Make).unwrap(), MAKE);
        assert_eq!(dec.get_tag_ascii_string(Tag::Model).unwrap(), MODEL);
        assert_eq!(
            dec.get_tag_ascii_string(Tag::ImageDescription).unwrap(),
            DESC
        );
        assert_eq!(dec.get_tag_u8_vec(Tag::IccProfile).unwrap(), ICC);

        let image = dec.read_image().unwrap();
        if bits == 8 {
            match image {
                tiff::decoder::DecodingResult::U8(v) => assert_eq!(v, data),
                other => panic!("expected 8-bit samples, got {other:?}"),
            }
        } else {
            let expected: Vec<u16> = data
                .chunks_exact(2)
                .map(|c| u16::from_ne_bytes([c[0], c[1]]))
                .collect();
            match image {
                tiff::decoder::DecodingResult::U16(v) => assert_eq!(v, expected),
                other => panic!("expected 16-bit samples, got {other:?}"),
            }
        }
    }

    #[test]
    fn single_pixel() {
        round_trip(1, 1, 8);
        round_trip(1, 1, 16);
    }

    #[test]
    fn odd_size() {
        round_trip(37, 19, 8);
        round_trip(37, 19, 16);
    }

    #[test]
    fn many_strips() {
        round_trip(300, 200, 8);
        round_trip(300, 200, 16);
    }

    /// A tall 16-bit image is split into several strips whose streams decode
    /// back-to-back to the original samples.
    #[test]
    fn every_strip_round_trips() {
        let (w, h) = (64, 1000);
        let bytes = encoded(w, h, 16);
        let mut dec = Decoder::new(Cursor::new(bytes)).unwrap();
        let rows_per_strip = dec.get_tag_u32(Tag::RowsPerStrip).unwrap() as usize;
        assert!(h.div_ceil(rows_per_strip) > 1, "expected several strips");
        let expected: Vec<u16> = samples(w, h, 16)
            .chunks_exact(2)
            .map(|c| u16::from_ne_bytes([c[0], c[1]]))
            .collect();
        match dec.read_image().unwrap() {
            tiff::decoder::DecodingResult::U16(v) => assert_eq!(v, expected),
            other => panic!("expected 16-bit samples, got {other:?}"),
        }
    }
}

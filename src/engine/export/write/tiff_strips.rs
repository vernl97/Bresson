//! Deflate-compressed TIFF writing with the strips compressed in parallel.
//!
//! The `tiff` crate's `ImageEncoder` compresses every strip on the calling
//! thread, which dominates a 16-bit export of a 16 MP frame. A TIFF is just a
//! header, a run of independent zlib streams and one IFD, so here the strips
//! are deflated in parallel on the rayon pool and the file is then written with
//! the crate's low-level `DirectoryEncoder`, reproducing the tag set of the
//! `ImageEncoder` path exactly (Compression = 8, Predictor = 1, no
//! PlanarConfiguration).
//!
//! The strips are also where the 8/16-bit samples are made: quantizing floats
//! into each strip's own buffer fuses the sample pass with the deflate, so a
//! 16 MP export never materialises a whole-frame `u16` (92 MB) or `u8` (46 MB)
//! image, and every worker thread keeps one deflate stream (and its hash
//! tables) for all of its strips.

use std::fs::File;
use std::io::{BufWriter, Seek, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use flate2::{Compress, Compression as FlateLevel, FlushCompress, Status};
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
/// Strips per thread: a frame whose strips would otherwise fit in fewer
/// queues than that is cut finer, so an E-core straggler cannot leave the
/// P-cores idle at the tail.
const STRIPS_PER_THREAD: usize = 2;
/// The `tiff` crate's `DeflateLevel::Balanced`, which the export used before.
const LEVEL: u32 = 6;
/// Samples per pixel of the RGB positive.
const CHANNELS: usize = 3;
/// File buffer: the strips of a 16 MP 16-bit TIFF are ~90 MB, so the default
/// 8 KiB would cost thousands of write syscalls.
const WRITE_BYTES: usize = 1 << 20;

/// Write the frame's floats to `path` as a standard TIFF with Adobe Deflate
/// strips, plus the ICC and film tags the export has always written: the
/// samples are quantized into each strip as it is deflated, so no whole-frame
/// sample buffer (`u16` or `u8`) exists.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_pixels_file(
    path: &Path,
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    sixteen: bool,
    icc: &[u8],
    make: &str,
    model: &str,
    desc: &str,
) -> Result<()> {
    let f = BufWriter::with_capacity(
        WRITE_BYTES,
        File::create(path).with_context(|| format!("create {}", path.display()))?,
    );
    write_pixels(f, w, h, px, sixteen, icc, make, model, desc)
        .with_context(|| format!("write {}", path.display()))
}

/// `write_pixels` on a sample buffer instead of floats (the tests check the
/// quantized path against it).
#[cfg(test)]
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
    write_strips(
        out,
        w,
        h,
        bits,
        rows_per_strip,
        &strips,
        icc,
        make,
        model,
        desc,
    )
}

/// `write_pixels_file` on any seekable sink (the tests encode into memory).
#[allow(clippy::too_many_arguments)]
fn write_pixels<W: Write + Seek>(
    out: W,
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    sixteen: bool,
    icc: &[u8],
    make: &str,
    model: &str,
    desc: &str,
) -> Result<()> {
    if w == 0 || h == 0 {
        bail!("cannot write a {w}x{h} image");
    }
    let expected = w.checked_mul(h).context("image too large")?;
    if px.len() != expected {
        bail!(
            "{} pixels for a {w}x{h} image, expected {expected}",
            px.len()
        );
    }
    let (rows_per_strip, strips) = compress_pixel_strips(w, h, px, sixteen)?;
    write_strips(
        out,
        w,
        h,
        if sixteen { 16 } else { 8 },
        rows_per_strip,
        &strips,
        icc,
        make,
        model,
        desc,
    )
}

/// The TIFF around the deflated strips: the strip data as one contiguous run
/// of zlib streams, then the tag values and the IFD.
#[allow(clippy::too_many_arguments)]
fn write_strips<W: Write + Seek>(
    out: W,
    w: usize,
    h: usize,
    bits: u16,
    rows_per_strip: usize,
    strips: &[Vec<u8>],
    icc: &[u8],
    make: &str,
    model: &str,
    desc: &str,
) -> Result<()> {
    let mut enc = TiffEncoder::new(out)?;
    let mut dir = enc.image_directory()?;
    let mut offsets = Vec::with_capacity(strips.len());
    let mut counts = Vec::with_capacity(strips.len());
    for strip in strips {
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

/// A deflate stream and its input buffers, made once per rayon worker (a new
/// `Compress` allocates its whole hash table) and reused strip by strip.
struct Deflater {
    comp: Compress,
    /// The strip's 16-bit samples, native endian.
    wide: Vec<u16>,
    /// The strip's 8-bit samples.
    raw: Vec<u8>,
}

impl Deflater {
    /// `raw_bytes`: the strip as it is fed to the compressor.
    fn new(raw_bytes: usize) -> Self {
        Self {
            comp: Compress::new(FlateLevel::new(LEVEL), true),
            wide: Vec::with_capacity(raw_bytes / 2),
            raw: Vec::with_capacity(raw_bytes),
        }
    }

    /// The zlib stream of the strip in `self.raw`.
    fn deflate_raw(&mut self) -> std::io::Result<Vec<u8>> {
        deflate(&mut self.comp, &self.raw)
    }

    /// The zlib stream of the strip in `self.wide`, read as native-endian
    /// sample bytes without copying it out first.
    fn deflate_wide(&mut self) -> std::io::Result<Vec<u8>> {
        deflate(&mut self.comp, bytemuck::cast_slice(&self.wide))
    }
}

/// Rows per strip: as many as fit under [`STRIP_BYTES`], but few enough rows
/// that every rayon thread gets [`STRIPS_PER_THREAD`] strips. Whole rows only,
/// so every strip boundary is a row boundary.
fn rows_per_strip(w: usize, h: usize, bytes_per_px: usize) -> usize {
    let by_bytes = (STRIP_BYTES / (w * bytes_per_px)).clamp(1, h);
    let by_tail = h
        .div_ceil(rayon::current_num_threads() * STRIPS_PER_THREAD)
        .max(1);
    by_bytes.min(by_tail)
}

/// Deflate each strip of whole rows in parallel. Returns the `RowsPerStrip`
/// tag value and the zlib streams in file order.
#[cfg(test)]
fn compress_strips(
    w: usize,
    h: usize,
    samples: &[u8],
    bytes_per_px: usize,
) -> Result<(usize, Vec<Vec<u8>>)> {
    let rows_per_strip = rows_per_strip(w, h, bytes_per_px);
    let strip_bytes = w * bytes_per_px * rows_per_strip;
    // Every strip boundary is a row boundary, so the last chunk is the last strip.
    let strips = samples
        .par_chunks(strip_bytes)
        .map_init(|| Deflater::new(0), |d, raw| deflate(&mut d.comp, raw))
        .collect::<std::io::Result<Vec<_>>>()?;
    Ok((rows_per_strip, strips))
}

/// Quantize the frame into each strip and deflate it there: the samples of a
/// strip never leave the cache between the float read and the compressor.
fn compress_pixel_strips(
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    sixteen: bool,
) -> Result<(usize, Vec<Vec<u8>>)> {
    let bytes_per_px = CHANNELS * if sixteen { 2 } else { 1 };
    let rows_per_strip = rows_per_strip(w, h, bytes_per_px);
    let strip_px = w * rows_per_strip;
    let strips = px
        .par_chunks(strip_px)
        .map_init(
            || Deflater::new(strip_px * bytes_per_px),
            |d, strip| {
                // Sixteen at a time on NEON, bit for bit
                // `(v.clamp(0, 1) * 65535).round() as u16` (or `* 255`), and
                // straight into the deflate input: 16-bit samples are native
                // endian, as the whole-frame buffer had them.
                if sixteen {
                    d.wide.resize(strip.len() * CHANNELS, 0);
                    super::quantize_u16_slice(strip, &mut d.wide);
                    d.deflate_wide()
                } else {
                    d.raw.resize(strip.len() * CHANNELS, 0);
                    super::quantize_u8_slice(strip, &mut d.raw);
                    d.deflate_raw()
                }
            },
        )
        .collect::<std::io::Result<Vec<_>>>()?;
    Ok((rows_per_strip, strips))
}

/// One strip as a zlib stream (TIFF Compression = 8, Adobe Deflate). The
/// stream is reused across strips (`reset`, `Finish` for every strip), which
/// is byte-identical to a fresh `ZlibEncoder` per strip.
fn deflate(comp: &mut Compress, raw: &[u8]) -> std::io::Result<Vec<u8>> {
    comp.reset();
    let mut out = Vec::with_capacity(raw.len() / 2 + 64);
    let mut in_off = 0;
    loop {
        let (before_in, before_out) = (comp.total_in(), comp.total_out());
        let status = comp
            .compress_vec(&raw[in_off..], &mut out, FlushCompress::Finish)
            .map_err(std::io::Error::from)?;
        in_off += (comp.total_in() - before_in) as usize;
        if matches!(status, Status::StreamEnd) {
            return Ok(out);
        }
        // The output buffer is full (or deflate has nothing to write into):
        // hand it more room and carry on. Growth guarantees progress.
        if comp.total_out() == before_out || out.len() == out.capacity() {
            out.reserve((out.capacity() / 2).max(1024));
        }
    }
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

    /// The same samples as the floats [`write_pixels_file`] takes: every
    /// value is exactly one sample of the ramp.
    fn pixels(w: usize, h: usize, bits: u16) -> Vec<[f32; 3]> {
        let mask = (1u32 << bits) - 1;
        let v: Vec<f32> = (0..w * h * 3)
            .map(|i| ((i as u32 * 37 + 11) & mask) as f32 / mask as f32)
            .collect();
        v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
    }

    /// The samples quantized to `bits` per channel, as the export stores them.
    fn from_pixels(px: &[[f32; 3]], bits: u16) -> Vec<u8> {
        let mask = (1u32 << bits) - 1;
        let mut v = Vec::with_capacity(px.len() * 3 * usize::from(bits / 8));
        for p in px {
            for &s in p {
                let q = (s.clamp(0.0, 1.0) * mask as f32).round() as u32;
                if bits == 8 {
                    v.push(q as u8);
                } else {
                    v.extend_from_slice(&(q as u16).to_ne_bytes());
                }
            }
        }
        v
    }

    fn encoded_data(w: usize, h: usize, data: &[u8], bits: u16) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        write(&mut out, w, h, data, bits, ICC, MAKE, MODEL, DESC).unwrap();
        out.into_inner()
    }

    fn encoded(w: usize, h: usize, bits: u16) -> Vec<u8> {
        encoded_data(w, h, &samples(w, h, bits), bits)
    }

    fn encoded_pixels(px: &[[f32; 3]], w: usize, h: usize, sixteen: bool) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        write_pixels(&mut out, w, h, px, sixteen, ICC, MAKE, MODEL, DESC).unwrap();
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

    /// Writing the floats straight into the strips gives the same file as
    /// writing an already quantized sample buffer, and the same samples back.
    #[test]
    fn pixels_match_the_sample_buffer() {
        for (bits, sixteen) in [(8u16, false), (16, true)] {
            let (w, h) = (301, 155);
            let px = pixels(w, h, bits);
            let data = from_pixels(&px, bits);
            assert_eq!(data, samples(w, h, bits), "{bits}-bit samples");

            let from_floats = encoded_pixels(&px, w, h, sixteen);
            assert_eq!(
                from_floats,
                encoded_data(w, h, &data, bits),
                "{bits}-bit file"
            );

            let mut dec = Decoder::new(Cursor::new(from_floats.as_slice())).unwrap();
            let image = dec.read_image().unwrap();
            if sixteen {
                let expected: Vec<u16> = data
                    .chunks_exact(2)
                    .map(|c| u16::from_ne_bytes([c[0], c[1]]))
                    .collect();
                match image {
                    tiff::decoder::DecodingResult::U16(v) => assert_eq!(v, expected),
                    other => panic!("expected 16-bit samples, got {other:?}"),
                }
            } else {
                match image {
                    tiff::decoder::DecodingResult::U8(v) => assert_eq!(v, data),
                    other => panic!("expected 8-bit samples, got {other:?}"),
                }
            }
        }
    }
}

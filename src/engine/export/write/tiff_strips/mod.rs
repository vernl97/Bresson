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

mod quantize;

#[cfg(test)]
mod tests;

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

    let (rows_per_strip, strips) = quantize::compress_strips(w, h, samples, bytes_per_px)?;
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
    let (rows_per_strip, strips) = quantize::compress_pixel_strips(w, h, px, sixteen)?;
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

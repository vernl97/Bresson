//! Baseline 4:4:4 JPEG encoding in parallel strips.
//!
//! The `image` crate's encoder writes one scan stream single-threaded. Here
//! the picture is cut into horizontal strips of whole MCU rows; each strip is
//! encoded on its own and the scans are joined with restart markers, with a
//! DRI segment telling the decoder the interval. A restart marker resets the
//! DC predictors exactly as the start of a strip does, so the merged file
//! decodes to the same pixels as one single-stream encode. The only cost is a
//! couple of bytes per strip, so the output stays the same quality, tables,
//! subsampling and metadata as before.

use image::ImageEncoder;
use rayon::prelude::*;

use super::*;

/// A baseline 4:4:4 MCU is one 8 × 8 block of every component.
const MCU: usize = 8;
/// Strips per thread. Small units matter more than stream overhead: a 12 MP
/// frame becomes ~48 strips, so a slow E-core picking up the last one cannot
/// leave the P-cores idle at the tail, and each strip only pays for its own
/// restart marker (a couple of bytes).
const STRIPS_PER_THREAD: usize = 6;

#[cfg(test)]
mod tests;

/// One JPEG of `rows` pixel rows of RGB data, optionally with EXIF and ICC.
fn encode_strip(
    data: &[u8],
    w: usize,
    rows: usize,
    quality: u8,
    exif: Option<&[u8]>,
    icc: Option<&[u8]>,
) -> Result<Vec<u8>> {
    // A 4:4:4 scan of a photographic strip is under a byte per pixel; the
    // slack covers the header, the metadata and the odd worst case, so the
    // entropy coder does not grow the buffer strip after strip.
    let mut out = Vec::with_capacity(w * rows / 2 + 4096);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    // The encoder cannot reject these two, it only stores them.
    if let Some(exif) = exif {
        let _ = enc.set_exif_metadata(exif.to_vec());
    }
    if let Some(icc) = icc {
        let _ = enc.set_icc_profile(icc.to_vec());
    }
    enc.write_image(data, w as u32, rows as u32, image::ExtendedColorType::Rgb8)?;
    Ok(out)
}

/// The strip plan in MCU rows: how many MCU rows per strip and how many
/// strips. `None` when the picture is too small or too wide to split.
fn strip_plan(w: usize, h: usize) -> Option<(usize, usize)> {
    let mcu_cols = w.div_ceil(MCU);
    // The restart interval counts MCUs, so a strip's count must fit in u16.
    if mcu_cols == 0 || mcu_cols > u16::MAX as usize {
        return None;
    }
    let mcu_rows = h.div_ceil(MCU);
    let max_per_strip = (u16::MAX as usize / mcu_cols).max(1);
    let wanted = (rayon::current_num_threads() * STRIPS_PER_THREAD).max(1);
    let per = mcu_rows
        .div_ceil(wanted.min(mcu_rows))
        .min(max_per_strip)
        .max(1);
    let strips = mcu_rows.div_ceil(per);
    (strips > 1).then_some((per, strips))
}

/// Where a strip's 8-bit RGB samples come from: the rendered frame, which is
/// quantized strip by strip so a 16 MP export never materialises its 46 MB
/// `u8` image (the tests feed the encoder an 8-bit buffer instead).
#[derive(Clone, Copy)]
enum Source<'a> {
    /// An 8-bit sample buffer (the tests' reference path).
    #[cfg(test)]
    Bytes(&'a [u8]),
    Pixels(&'a [[f32; 3]]),
}

impl Source<'_> {
    /// `buf` = the 8-bit RGB samples of rows `y0 .. y1`.
    fn fill(&self, buf: &mut Vec<u8>, w: usize, y0: usize, y1: usize) {
        match *self {
            #[cfg(test)]
            Source::Bytes(data) => {
                buf.clear();
                buf.extend_from_slice(&data[y0 * w * 3..y1 * w * 3]);
            }
            Source::Pixels(px) => {
                // Sixteen samples at a time on NEON, straight into the strip's
                // own buffer: no 46 MB `u8` frame ever exists.
                let rows = &px[y0 * w..y1 * w];
                buf.resize(rows.len() * 3, 0);
                super::quantize_u8_slice(rows, buf);
            }
        }
    }
}

/// The strips of `h` rows (the plan splits a 12 MP frame into dozens) or, for
/// a small picture, the whole frame as one stream.
fn encode_source(
    w: usize,
    h: usize,
    src: Source<'_>,
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    anyhow::ensure!(w > 0 && h > 0, "empty image");
    anyhow::ensure!(
        w <= u16::MAX as usize && h <= u16::MAX as usize,
        "image too large for baseline JPEG"
    );
    let exif = build_exif(meta);
    let exif = (!exif.is_empty()).then_some(exif);
    let icc = (!icc.is_empty()).then_some(icc);
    let Some((mcu_rows_per_strip, strips)) = strip_plan(w, h) else {
        let mut buf = Vec::with_capacity(w * h * 3);
        src.fill(&mut buf, w, 0, h);
        return encode_strip(&buf, w, h, quality, exif.as_deref(), icc);
    };
    let rows_per_strip = mcu_rows_per_strip * MCU;
    let restart = (mcu_rows_per_strip * w.div_ceil(MCU)) as u16;
    let parts: Vec<Vec<u8>> = (0..strips)
        .into_par_iter()
        .map_init(Vec::new, |buf, i| {
            let y0 = i * rows_per_strip;
            let y1 = (y0 + rows_per_strip).min(h);
            // Only the first strip carries the file's metadata segments.
            let (exif, icc) = if i == 0 {
                (exif.as_deref(), icc)
            } else {
                (None, None)
            };
            src.fill(buf, w, y0, y1);
            encode_strip(buf, w, y1 - y0, quality, exif, icc)
        })
        .collect::<Result<Vec<_>>>()?;
    join_strips(parts, h, restart)
}

/// Encode 8-bit RGB pixels as a baseline JPEG (the tests' reference path).
#[cfg(test)]
pub(super) fn encode_rgb(
    w: usize,
    h: usize,
    data: &[u8],
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    anyhow::ensure!(
        data.len() == w.saturating_mul(h).saturating_mul(3),
        "JPEG buffer size mismatch"
    );
    encode_source(w, h, Source::Bytes(data), quality, icc, meta)
}

/// Encode the rendered frame as a baseline JPEG, quantizing `px` to 8 bits
/// inside each strip.
pub(super) fn encode_pixels(
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    anyhow::ensure!(px.len() == w.saturating_mul(h), "JPEG buffer size mismatch");
    encode_source(w, h, Source::Pixels(px), quality, icc, meta)
}

/// Encode an 8-bit greyscale image (the HDR gain map) as one stream.
pub(crate) fn encode_gray(w: usize, h: usize, data: &[u8], quality: u8) -> Result<Vec<u8>> {
    anyhow::ensure!(w > 0 && h > 0, "empty image");
    anyhow::ensure!(data.len() == w * h, "JPEG buffer size mismatch");
    anyhow::ensure!(
        w <= u16::MAX as usize && h <= u16::MAX as usize,
        "image too large for baseline JPEG"
    );
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).write_image(
        data,
        w as u32,
        h as u32,
        image::ExtendedColorType::L8,
    )?;
    Ok(out)
}

/// Walk the leading markers of a JPEG to the segment with `wanted`.
fn find_segment(jpeg: &[u8], wanted: u8) -> Option<usize> {
    let mut i = 2;
    while i + 4 <= jpeg.len() {
        if jpeg[i] != 0xFF {
            return None;
        }
        let marker = jpeg[i + 1];
        if marker == wanted {
            return Some(i);
        }
        // Standalone markers carry no length.
        if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        i += 2 + len;
    }
    None
}

/// Offset just past the SOS segment: the start of the entropy-coded data.
fn scan_start(jpeg: &[u8]) -> Option<usize> {
    let at = find_segment(jpeg, 0xDA)?;
    let len = u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]) as usize;
    let end = at + 2 + len;
    (end <= jpeg.len()).then_some(end)
}

/// Set the frame height in the SOF segment of a header (the first strip was
/// encoded with the strip's height).
fn set_sof_height(header: &mut [u8], h: u16) -> Result<()> {
    let i = find_segment(header, 0xC0)
        .ok_or_else(|| anyhow::anyhow!("JPEG header has no baseline SOF segment"))?;
    anyhow::ensure!(i + 7 <= header.len(), "truncated SOF segment");
    header[i + 5..i + 7].copy_from_slice(&h.to_be_bytes());
    Ok(())
}

/// Insert a DRI segment (restart interval in MCUs) before the SOS segment.
fn insert_dri(jpeg: &mut Vec<u8>, interval: u16) -> Result<()> {
    let i = find_segment(jpeg, 0xDA)
        .ok_or_else(|| anyhow::anyhow!("JPEG header has no SOS segment"))?;
    let old_len = jpeg.len();
    jpeg.resize(old_len + 6, 0);
    jpeg.copy_within(i..old_len, i + 6);
    let [hi, lo] = interval.to_be_bytes();
    jpeg[i..i + 6].copy_from_slice(&[0xFF, 0xDD, 0x00, 0x04, hi, lo]);
    Ok(())
}

/// The header and scans of the strips as one JPEG: the first strip's header
/// (with the full height and a restart interval) and every scan, separated by
/// RST markers. The first strip's buffer is reused and grown in place.
fn join_strips(parts: Vec<Vec<u8>>, h: usize, interval: u16) -> Result<Vec<u8>> {
    let extra = parts.iter().map(Vec::len).sum::<usize>() + 16;
    let mut it = parts.into_iter();
    let mut out = it
        .next()
        .ok_or_else(|| anyhow::anyhow!("JPEG has no strips"))?;
    out.reserve(extra.saturating_sub(out.len()));
    let at = scan_start(&out).ok_or_else(|| anyhow::anyhow!("JPEG header has no SOS segment"))?;
    anyhow::ensure!(out.len() >= at + 2, "truncated JPEG scan");
    set_sof_height(&mut out, h as u16)?;
    insert_dri(&mut out, interval)?;
    out.truncate(out.len() - 2); // drop the first strip's EOI
    for (i, part) in it.enumerate() {
        let i = i + 1;
        let at =
            scan_start(&part).ok_or_else(|| anyhow::anyhow!("JPEG header has no SOS segment"))?;
        anyhow::ensure!(part.len() >= at + 2, "truncated JPEG scan");
        out.extend_from_slice(&[0xFF, 0xD0 + (i as u8 & 7)]);
        out.extend_from_slice(&part[at..part.len() - 2]);
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(out)
}

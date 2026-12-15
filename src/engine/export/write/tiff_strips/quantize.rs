//! Quantizing the frame into strips and deflating each strip in parallel.

use std::cell::RefCell;

use anyhow::Result;
use flate2::{Compress, Compression as FlateLevel, FlushCompress, Status};
use rayon::prelude::*;

use super::{CHANNELS, LEVEL, STRIP_BYTES, STRIPS_PER_THREAD};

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
    fn new() -> Self {
        Self {
            comp: Compress::new(FlateLevel::new(LEVEL), true),
            wide: Vec::new(),
            raw: Vec::new(),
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

thread_local! {
    /// One deflater per worker, kept across strips and export calls so the
    /// hash tables and strip buffers are allocated once per thread.
    static DEFLATER: RefCell<Option<Deflater>> = const { RefCell::new(None) };
}

fn with_deflater<T>(f: impl FnOnce(&mut Deflater) -> T) -> T {
    DEFLATER.with(|cell| {
        let mut slot = cell.borrow_mut();
        f(slot.get_or_insert_with(Deflater::new))
    })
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
pub(super) fn compress_strips(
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
        .map(|raw| with_deflater(|d| deflate(&mut d.comp, raw)))
        .collect::<std::io::Result<Vec<_>>>()?;
    Ok((rows_per_strip, strips))
}

/// Quantize the frame into each strip and deflate it there: the samples of a
/// strip never leave the cache between the float read and the compressor.
pub(super) fn compress_pixel_strips(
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
        .map(|strip| {
            with_deflater(|d| {
                // Sixteen at a time on NEON, bit for bit
                // `(v.clamp(0, 1) * 65535).round() as u16` (or `* 255`), and
                // straight into the deflate input: 16-bit samples are native
                // endian, as the whole-frame buffer had them.
                if sixteen {
                    d.wide.resize(strip.len() * CHANNELS, 0);
                    super::super::quantize_u16_slice(strip, &mut d.wide);
                    d.deflate_wide()
                } else {
                    d.raw.resize(strip.len() * CHANNELS, 0);
                    super::super::quantize_u8_slice(strip, &mut d.raw);
                    d.deflate_raw()
                }
            })
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    Ok((rows_per_strip, strips))
}

/// One strip as a zlib stream (TIFF Compression = 8, Adobe Deflate). The
/// stream is reused across strips (`reset`, `Finish` for every strip), which
/// is byte-identical to a fresh `ZlibEncoder` per strip.
fn deflate(comp: &mut Compress, raw: &[u8]) -> std::io::Result<Vec<u8>> {
    comp.reset();
    // Photographic 16-bit strips at level 6 compress to roughly 60–75 % of
    // their raw size; starting at three quarters avoids a reallocation (and
    // copy of the whole compressed strip) on the common path.
    let mut out = Vec::with_capacity(raw.len() * 3 / 4 + 4096);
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

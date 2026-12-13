//! HDR gain-map JPEGs (Ultra HDR / Adobe gain map, with ISO 21496-1).
//!
//! The file is the SDR export unchanged, which every viewer shows, followed
//! by a quarter-size greyscale JPEG of the log2 gain that takes it to its HDR
//! rendition (`Renderer::hdr_gain`). HDR displays apply the gain as far as
//! their headroom allows. The primary image carries the `hdrgm` XMP with the
//! container directory, the ISO 21496-1 version block and an MPF index
//! pointing at the gain map; the gain map carries the `hdrgm` XMP values and
//! the ISO 21496-1 metadata in binary.

use rayon::prelude::*;

use crate::engine::curve::{CurveLut, PRINT_TONE_PER_STOP};
use crate::engine::pipeline::Negative;

mod segments;
#[cfg(test)]
mod tests;

pub use segments::assemble;

/// Gain-map resolution: one sample per `SCALE` × `SCALE` pixels.
pub const SCALE: usize = 4;
/// Offsets added to SDR and HDR linear values before the ratio (both).
const OFFSET: f64 = 1.0 / 64.0;
/// Below this log2 gain (about 3 %) a frame has no highlights to lift.
const MIN_LOG2: f32 = 0.05;
/// Denominator of the ISO 21496-1 fractions.
const DENOM: u32 = 1_000_000;
/// Above this many blocks, quantizing the map is worth a parallel pass.
const PARALLEL_QUANTIZE: usize = 65_536;

const XMP_NS: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const ISO_NS: &[u8] = b"urn:iso:std:iso:ts:21496:-1\0";

/// The gain map's range: log2 gains 0 … `max_log2`, linearly in 0 … 255.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GainMeta {
    pub max_log2: f32,
}

/// The quarter-size log2 gain map of a `w` × `h` gain buffer, as 8-bit
/// values with its range; `None` when nothing in the frame is lifted.
#[cfg(test)]
pub fn encode_gain_map(
    gain: &[f32],
    w: usize,
    h: usize,
) -> Option<(Vec<u8>, usize, usize, GainMeta)> {
    let (gw, gh) = (w.div_ceil(SCALE), h.div_ceil(SCALE));
    let mut log = vec![0f32; gw * gh];
    // Guarded because `par_chunks_mut` rejects a zero chunk size.
    if gw != 0 {
        log.par_chunks_mut(gw).enumerate().for_each(|(gy, row)| {
            for (gx, out) in row.iter_mut().enumerate() {
                let (y0, x0) = (gy * SCALE, gx * SCALE);
                let (y1, x1) = ((y0 + SCALE).min(h), (x0 + SCALE).min(w));
                let mut sum = 0f32;
                if y1 == y0 + SCALE && x1 == x0 + SCALE {
                    // Interior block: the common case, with no per-pixel
                    // bounds and a constant (power-of-two) divisor.
                    for y in y0..y1 {
                        let start = y * w + x0;
                        for &g in &gain[start..start + SCALE] {
                            sum += g.max(1.0).log2();
                        }
                    }
                    *out = sum * (1.0 / 16.0);
                } else {
                    for y in y0..y1 {
                        for x in x0..x1 {
                            sum += gain[y * w + x].max(1.0).log2();
                        }
                    }
                    *out = sum / ((y1 - y0) * (x1 - x0)) as f32;
                }
            }
        });
    }
    finish(log, gw, gh)
}

/// The quarter-size log2 gain map of `neg`'s print, taken straight from the
/// negative: each block averages the log2 gain of its pixels' brightest
/// print tone (`CurveLut::max_print_tone`, dodge & burn included when
/// `use_local`), which agrees with [`encode_gain_map`] on `Renderer::hdr_gain`
/// within a code value. It skips both the per-pixel gain buffer (64 MB for
/// 16 MP) and its log2 per pixel: the 8192-entry gain table is turned into
/// log2 once, and interpolating it is within 1e-6 of the log2 of the
/// interpolated gain.
pub fn encode_gain_map_from_negative(
    neg: &Negative,
    lut: &CurveLut,
    use_local: bool,
) -> Option<(Vec<u8>, usize, usize, GainMeta)> {
    let (w, h) = (neg.width, neg.height);
    if w == 0 || h == 0 || neg.data.len() != w * h {
        return None;
    }
    let table: Vec<f32> = lut
        .hdr_gain_table()
        .into_iter()
        .map(|g| g.max(1.0).log2())
        .collect();
    let tables = lut.tables();
    let local = neg
        .local
        .as_deref()
        .filter(|l| use_local && l.len() == neg.data.len());
    let (gw, gh) = (w.div_ceil(SCALE), h.div_ceil(SCALE));
    let mut log = vec![0f32; gw * gh];
    log.par_chunks_mut(gw).enumerate().for_each(|(gy, row)| {
        let y0 = gy * SCALE;
        let y1 = (y0 + SCALE).min(h);
        for (gx, out) in row.iter_mut().enumerate() {
            let x0 = gx * SCALE;
            let x1 = (x0 + SCALE).min(w);
            let mut sum = 0f32;
            for y in y0..y1 {
                let base = y * w;
                for x in x0..x1 {
                    let i = base + x;
                    let ev = local.map_or(0.0, |l| l[i]);
                    let tone = tables.max_print_tone(neg.data[i], ev * PRINT_TONE_PER_STOP);
                    sum += CurveLut::gain_at(&table, tone);
                }
            }
            *out = sum / ((y1 - y0) * (x1 - x0)) as f32;
        }
    });
    finish(log, gw, gh)
}

/// The 8-bit block-averaged `log` gains with their range; `None` when the
/// frame has no highlights to lift.
fn finish(log: Vec<f32>, gw: usize, gh: usize) -> Option<(Vec<u8>, usize, usize, GainMeta)> {
    // `f32::max` ignores NaN, so the reduction order does not matter.
    let max_log2 = log.par_iter().copied().reduce(|| 0.0, f32::max);
    if max_log2 < MIN_LOG2 {
        return None;
    }
    let quantize = |&v: &f32| (v / max_log2 * 255.0).round().clamp(0.0, 255.0) as u8;
    let q: Vec<u8> = if log.len() > PARALLEL_QUANTIZE {
        log.par_iter().map(quantize).collect()
    } else {
        log.iter().map(quantize).collect()
    };
    Some((q, gw, gh, GainMeta { max_log2 }))
}

//! Fused Deflate-strip decoding + proxy downscale, preserving the exact
//! row/column addition order of `geometry::downscale`.
//!
//! Each strip is decompressed and converted in one parallel pass. Output rows
//! whose source box starts inside a strip are accumulated (and finished) right
//! there; rows whose box continues into a later strip are saved as raw rows
//! and continued in a final merge pass over only those boundary rows. That
//! avoids materialising a full-resolution float frame or a whole decompressed
//! raw plane while still matching full-load + downscale bit for bit.

use std::io::Read;

use flate2::read::ZlibDecoder;
use rayon::prelude::*;

use super::bitmap::PxLut;
use super::proxy::{Plan, convert_accum_row};

struct Job<'a> {
    si: usize,
    owned: &'a mut [[f32; 3]],
    saved: &'a mut [u8],
}

#[allow(clippy::too_many_arguments)]
pub(super) fn deflate_proxy(
    plan: &Plan,
    h: usize,
    bytes: &[u8],
    offsets: &[u64],
    counts: &[u64],
    rows_per_strip: usize,
    row_bytes: usize,
    sample_bytes: usize,
    le: bool,
    lut: &PxLut,
    predictor: u32,
) -> Option<Vec<[f32; 3]>> {
    let nstrips = offsets.len();
    let mut row_count = vec![0usize; nstrips];
    let mut oy_starts = vec![0usize; nstrips];
    let mut extra_count = vec![0usize; nstrips];
    for oy in 0..plan.oh {
        let (y0, y1) = plan.yb[oy];
        let owner = y0 / rows_per_strip;
        row_count[owner] += 1;
        let owner_end = ((owner + 1) * rows_per_strip).min(h);
        for sy in owner_end..y1 {
            extra_count[sy / rows_per_strip] += 1;
        }
    }
    let mut acc = 0;
    for si in 0..nstrips {
        oy_starts[si] = acc;
        acc += row_count[si];
    }
    let mut saved_starts = vec![0usize; nstrips];
    let mut total_extra = 0;
    for si in 0..nstrips {
        saved_starts[si] = total_extra;
        total_extra += extra_count[si];
    }
    let mut save_slot = vec![usize::MAX; h];
    let mut next = saved_starts.clone();
    for oy in 0..plan.oh {
        let (y0, y1) = plan.yb[oy];
        let owner = y0 / rows_per_strip;
        let owner_end = ((owner + 1) * rows_per_strip).min(h);
        for sy in owner_end..y1 {
            let si = sy / rows_per_strip;
            save_slot[sy] = next[si];
            next[si] += 1;
        }
    }

    let mut out = vec![[0.0f32; 3]; plan.ow * plan.oh];
    let mut saved = vec![0u8; total_extra * row_bytes];
    let mut jobs = Vec::with_capacity(nstrips);
    {
        let mut out_rest = out.as_mut_slice();
        let mut saved_rest = saved.as_mut_slice();
        for si in 0..nstrips {
            let (owned, tail) = out_rest.split_at_mut(row_count[si] * plan.ow);
            out_rest = tail;
            let (sv, tail) = saved_rest.split_at_mut(extra_count[si] * row_bytes);
            saved_rest = tail;
            jobs.push(Job {
                si,
                owned,
                saved: sv,
            });
        }
    }

    let params = (plan, bytes, sample_bytes, le, lut, predictor, row_bytes);
    let res =
        jobs.into_par_iter()
            .try_for_each_init(Vec::<u8>::new, |buf, job| -> Result<(), ()> {
                let (plan, bytes, sample_bytes, le, lut, predictor, row_bytes) = params;
                let si = job.si;
                let r0 = si * rows_per_strip;
                let rows = rows_per_strip.min(h - r0);
                let expected = rows * row_bytes;
                buf.clear();
                buf.resize(expected, 0);
                let off = offsets[si] as usize;
                let cnt = counts[si] as usize;
                let src = bytes.get(off..off.checked_add(cnt).ok_or(())?).ok_or(())?;
                let mut z = ZlibDecoder::new(src);
                z.read_exact(buf.as_mut_slice()).map_err(|_| ())?;
                for lr in 0..rows {
                    let sy = r0 + lr;
                    let slot = save_slot[sy];
                    if slot != usize::MAX {
                        let local = slot - saved_starts[si];
                        job.saved[local * row_bytes..(local + 1) * row_bytes]
                            .copy_from_slice(&buf[lr * row_bytes..(lr + 1) * row_bytes]);
                    }
                }
                let oy_start = oy_starts[si];
                let owner_end = ((si + 1) * rows_per_strip).min(h);
                for oj in 0..row_count[si] {
                    let oy = oy_start + oj;
                    let (y0, y1) = plan.yb[oy];
                    let row_out = &mut job.owned[oj * plan.ow..(oj + 1) * plan.ow];
                    let end = y1.min(owner_end);
                    for sy in y0..end {
                        let lr = sy - r0;
                        let raw = &buf[lr * row_bytes..(lr + 1) * row_bytes];
                        convert_accum_row(raw, row_out, &plan.xb, sample_bytes, le, lut, predictor);
                    }
                    if y1 <= owner_end {
                        plan.finish(oy, row_out);
                    }
                }
                Ok(())
            });
    if res.is_err() {
        return None;
    }

    if total_extra > 0 {
        let res = out.par_chunks_mut(plan.ow).enumerate().try_for_each(
            |(oy, row_out)| -> Result<(), ()> {
                let (y0, y1) = plan.yb[oy];
                let owner = y0 / rows_per_strip;
                let owner_end = ((owner + 1) * rows_per_strip).min(h);
                if y1 <= owner_end {
                    return Ok(());
                }
                for sy in owner_end..y1 {
                    let slot = save_slot[sy];
                    if slot == usize::MAX {
                        return Err(());
                    }
                    let raw = &saved[slot * row_bytes..(slot + 1) * row_bytes];
                    convert_accum_row(raw, row_out, &plan.xb, sample_bytes, le, lut, predictor);
                }
                plan.finish(oy, row_out);
                Ok(())
            },
        );
        if res.is_err() {
            return None;
        }
    }
    Some(out)
}

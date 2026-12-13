use anyhow::Result;
use rawler::RawImageData;
use rawler::rawimage::RawPhotometricInterpretation;

use super::Pixels;

/// Fast path for demosaiced (LinearRaw) scanner DNGs: crop and black/white
/// scaling straight from the integer samples, with an optional direct
/// block-average for proxies — no full-frame `f32` conversion at all.
pub(super) fn develop_linear_raw(
    raw: &rawler::RawImage,
    max_long_edge: Option<usize>,
) -> Result<Option<Pixels>> {
    if !matches!(raw.photometric, RawPhotometricInterpretation::LinearRaw)
        || raw.cpp != 3
        || raw.fuji_rotation_width.is_some()
    {
        return Ok(None);
    }
    let RawImageData::Integer(src) = &raw.data else {
        return Ok(None);
    };
    // `apply_scaling` handles uniform and per-RGB black/white levels; anything
    // with a repeating black-level pattern goes back to rawler.
    let black = raw.blacklevel.as_vec();
    let white = raw.whitelevel.as_vec();
    if black.len() != white.len() || !matches!(black.len(), 1 | 3) {
        return Ok(None);
    }
    let black = if black.len() == 1 {
        [black[0]; 3]
    } else {
        [black[0], black[1], black[2]]
    };
    let white = if white.len() == 1 {
        [white[0]; 3]
    } else {
        [white[0], white[1], white[2]]
    };
    let range = [
        white[0] - black[0],
        white[1] - black[1],
        white[2] - black[2],
    ];
    if range.iter().any(|d| *d <= 0.0) {
        return Ok(None);
    }
    let (w, h) = (raw.width, raw.height);
    // The crop rawler's `CropDefault` applies after its active-area step
    // (which is a no-op for LinearRaw).
    let mut rect = (0, 0, w, h);
    if let Some(mut crop) = raw.crop_area.or(raw.active_area) {
        if let Some(active) = raw.active_area {
            if crop.p.x < active.p.x || crop.p.y < active.p.y {
                return Ok(None);
            }
            crop.p.x -= active.p.x;
            crop.p.y -= active.p.y;
        }
        if (crop.d.w, crop.d.h) != (w, h) {
            if crop.p.x >= w || crop.p.y >= h {
                return Ok(None);
            }
            rect = (
                crop.p.x,
                crop.p.y,
                crop.d.w.min(w - crop.p.x),
                crop.d.h.min(h - crop.p.y),
            );
        }
    }
    let (cx, cy, cw, ch) = rect;
    if cw == 0 || ch == 0 {
        return Ok(None);
    }
    use rayon::prelude::*;
    match max_long_edge {
        Some(m) if cw.max(ch) > m => {
            // Exact same output dimensions and box-averaging bounds as
            // `geometry::downscale`, applied directly to the u16 samples so
            // proxies skip the full-res float buffer and still match full
            // develop + downscale pixel for pixel.
            let long = cw.max(ch);
            let scale = m as f64 / long as f64;
            let ow = ((cw as f64 * scale).round() as usize).max(1);
            let oh = ((ch as f64 * scale).round() as usize).max(1);
            let x_bounds: Vec<(usize, usize)> = (0..ow)
                .map(|x| {
                    let x0 = x * cw / ow;
                    let x1 = ((x + 1) * cw / ow).max(x0 + 1).min(cw);
                    (cx + x0, cx + x1)
                })
                .collect();
            let zero_black = black == [0.0; 3];
            let mut out = vec![[0.0f32; 3]; ow * oh];
            out.par_chunks_mut(ow).enumerate().for_each(|(by, row)| {
                let y0 = by * ch / oh;
                let y1 = ((by + 1) * ch / oh).max(y0 + 1).min(ch);
                let dy = y1 - y0;
                for (p, &(x0, x1)) in row.iter_mut().zip(&x_bounds) {
                    let n = (dy * (x1 - x0)) as f32;
                    if zero_black {
                        let mut sum = [0u64; 3];
                        for y in (cy + y0)..(cy + y1) {
                            let row_off = y * w;
                            for x in x0..x1 {
                                let i = (row_off + x) * 3;
                                sum[0] += src[i] as u64;
                                sum[1] += src[i + 1] as u64;
                                sum[2] += src[i + 2] as u64;
                            }
                        }
                        *p = [0, 1, 2].map(|c| (sum[c] as f32 / range[c]) / n);
                    } else {
                        let mut sum = [0.0f32; 3];
                        for y in (cy + y0)..(cy + y1) {
                            let row_off = y * w;
                            for x in x0..x1 {
                                let i = (row_off + x) * 3;
                                for c in 0..3 {
                                    sum[c] += (src[i + c] as f32 - black[c]).max(0.0) / range[c];
                                }
                            }
                        }
                        *p = [sum[0] / n, sum[1] / n, sum[2] / n];
                    }
                }
            });
            Ok(Some((out, ow, oh)))
        }
        _ => {
            let mut out = vec![[0.0f32; 3]; cw * ch];
            out.par_chunks_mut(cw).enumerate().for_each(|(y, row)| {
                let base = (cy + y) * w + cx;
                for (x, p) in row.iter_mut().enumerate() {
                    let i = (base + x) * 3;
                    *p = [0, 1, 2].map(|c| {
                        let d = src[i + c] as f32 - black[c];
                        d.max(0.0) / range[c]
                    });
                }
            });
            Ok(Some((out, cw, ch)))
        }
    }
}

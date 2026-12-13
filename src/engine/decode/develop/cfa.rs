use anyhow::{Result, anyhow};
use rawler::RawImageData;
use rawler::rawimage::RawPhotometricInterpretation;

use super::Pixels;

pub(super) fn develop_cfa(raw: &mut rawler::RawImage) -> Result<Option<Pixels>> {
    use rawler::imgop::sensor::{Demosaic, SensorType};
    use rawler::imgop::{Dim2, Point, Rect};
    let (cfa, colors, sensor) = {
        let RawPhotometricInterpretation::Cfa(config) = &raw.photometric else {
            return Ok(None);
        };
        if raw.cpp != 1 || !config.cfa.is_rgb() || raw.fuji_rotation_width.is_some() {
            return Ok(None);
        }
        (config.cfa.clone(), config.colors.clone(), config.sensor)
    };
    let (w, h) = (raw.width, raw.height);
    let roi = raw
        .active_area
        .unwrap_or(Rect::new(Point::new(0, 0), Dim2::new(w, h)));
    let (rx, ry, rw, rh) = (
        roi.p.x,
        roi.p.y,
        roi.d.w.min(w - roi.p.x),
        roi.d.h.min(h - roi.p.y),
    );
    if rw == 0 || rh == 0 {
        return Ok(None);
    }
    raw.apply_scaling().map_err(|e| anyhow!("scaling: {e}"))?;
    let crop = raw.crop_area.or(raw.active_area);
    let data = raw.data.as_f32();
    use rayon::prelude::*;
    let mut out = match sensor {
        SensorType::Bayer => {
            // Skip the copy when the active area already is the whole frame.
            let m: std::borrow::Cow<'_, [f32]> = if (rx, ry, rw, rh) == (0, 0, w, h) {
                std::borrow::Cow::Borrowed(&data[..])
            } else {
                let mut m = vec![0.0f32; rw * rh];
                m.par_chunks_mut(rw).enumerate().for_each(|(y, row)| {
                    let start = (ry + y) * w + rx;
                    row.copy_from_slice(&data[start..start + rw]);
                });
                std::borrow::Cow::Owned(m)
            };
            crate::engine::demosaic::rcd(&m, rw, rh, |r, c| cfa.color_at(ry + r, rx + c).min(2))
        }
        SensorType::Xtrans => {
            use rawler::imgop::sensor::xtrans::markesteijn::XTransMarkesteijnDemosaic;
            let pixels = rawler::pixarray::PixF32::new_with(data.to_vec(), w, h);
            XTransMarkesteijnDemosaic::new_pass_1()
                .demosaic(
                    &pixels,
                    &cfa,
                    &colors,
                    Rect::new(Point::new(rx, ry), Dim2::new(rw, rh)),
                )
                .data
        }
    };
    // Default crop, relative to the active area (as rawler's develop does).
    let (mut ow, mut oh) = (rw, rh);
    if let Some(mut crop) = crop {
        if let Some(a) = &raw.active_area {
            crop = crop.adapt(a);
        }
        let (cx, cy) = (crop.p.x.min(ow), crop.p.y.min(oh));
        let (cw, ch) = (crop.d.w.min(ow - cx), crop.d.h.min(oh - cy));
        if (cw, ch) != (ow, oh) && cw > 0 && ch > 0 {
            let mut dst = vec![[0.0f32; 3]; cw * ch];
            dst.par_chunks_mut(cw).enumerate().for_each(|(y, row)| {
                let start = (cy + y) * ow + cx;
                row.copy_from_slice(&out[start..start + cw]);
            });
            out = dst;
            (ow, oh) = (cw, ch);
        }
    }
    Ok(Some((out, ow, oh)))
}

/// The CFA pattern cell as (colour index, blacklevel index), see
/// `rawler`'s `correct_blacklevel_cfa`.
pub(super) struct CfaGrid<'a> {
    tab: &'a [(u8, u8)],
    cfa_w: usize,
    cfa_h: usize,
    x0: usize,
    y0: usize,
    rw: usize,
    block: usize,
    ow: usize,
    oh: usize,
}

impl CfaGrid<'_> {
    /// Per-output-pixel block average, with `value` giving the scaled sample
    /// at a source index and its CFA blacklevel slot.
    fn average<F>(&self, value: F) -> Vec<[f32; 3]>
    where
        F: Fn(usize, u8) -> f32 + Sync,
    {
        use rayon::prelude::*;
        let mut out = vec![[0.0f32; 3]; self.ow * self.oh];
        out.par_chunks_mut(self.ow)
            .enumerate()
            .for_each(|(by, line)| {
                for (bx, p) in line.iter_mut().enumerate() {
                    let mut sum = [0.0f32; 3];
                    let mut cnt = [0u32; 3];
                    let col0 = self.x0 + bx * self.block;
                    for yy in 0..self.block {
                        let row = self.y0 + by * self.block + yy;
                        let base = row * self.rw;
                        let trow = (row % self.cfa_h) * self.cfa_w;
                        let mut ci = col0 % self.cfa_w;
                        for xx in 0..self.block {
                            let (c, bi) = self.tab[trow + ci];
                            sum[c as usize] += value(base + col0 + xx, bi);
                            cnt[c as usize] += 1;
                            ci += 1;
                            if ci == self.cfa_w {
                                ci = 0;
                            }
                        }
                    }
                    *p = [0, 1, 2].map(|c| {
                        if cnt[c] > 0 {
                            sum[c] / cnt[c] as f32
                        } else {
                            0.0
                        }
                    });
                }
            });
        out
    }
}

/// Fast proxy path: black/white scaling then per-colour block averaging of the
/// CFA mosaic (no demosaic).
pub(super) fn bin_cfa(
    raw: &mut rawler::RawImage,
    max_long_edge: usize,
) -> Result<(Vec<[f32; 3]>, usize, usize)> {
    let cfa = match &raw.photometric {
        RawPhotometricInterpretation::Cfa(c) => c.cfa.clone(),
        _ => unreachable!(),
    };
    let rect = raw.crop_area.or(raw.active_area);
    let (x0, y0, cw, ch) = match rect {
        Some(r) => (
            r.p.x,
            r.p.y,
            r.d.w.min(raw.width - r.p.x),
            r.d.h.min(raw.height - r.p.y),
        ),
        None => (0, 0, raw.width, raw.height),
    };
    let long = cw.max(ch);
    // Block size: even (Bayer) and a multiple of 6 for X-Trans friendliness when large.
    let mut block = (long / max_long_edge).max(2);
    if block % 2 == 1 {
        block += 1;
    }
    let ow = cw / block;
    let oh = ch / block;
    if ow == 0 || oh == 0 {
        return Ok((Vec::new(), ow, oh));
    }
    let cfa_w = cfa.width.max(1);
    let cfa_h = cfa.height.max(1);
    let mut tab = vec![(0u8, 0u8); cfa_w * cfa_h];
    for (yy, line) in tab.chunks_mut(cfa_w).enumerate() {
        for (xx, cell) in line.iter_mut().enumerate() {
            let c = cfa.color_at(yy, xx).min(3);
            *cell = (
                if c == 3 { 1 } else { c as u8 },
                ((yy % 2) * 2 + (xx % 2)) as u8,
            );
        }
    }
    let grid = CfaGrid {
        tab: &tab,
        cfa_w,
        cfa_h,
        x0,
        y0,
        rw: raw.width,
        block,
        ow,
        oh,
    };
    // Integer samples with uniform per-CFA black/white levels can be scaled
    // and averaged in place, skipping `apply_scaling`'s full-frame Vec<f32>.
    if let RawImageData::Integer(src) = &raw.data {
        let black = raw.blacklevel.as_bayer_array();
        let white = raw.whitelevel.as_bayer_array();
        let range = [
            white[0] - black[0],
            white[1] - black[1],
            white[2] - black[2],
            white[3] - black[3],
        ];
        if range.iter().all(|d| *d > 0.0) {
            let data = grid.average(|i, b| {
                let b = b as usize;
                (src[i] as f32 - black[b]).max(0.0) / range[b]
            });
            return Ok((data, ow, oh));
        }
    }
    raw.apply_scaling().map_err(|e| anyhow!("scaling: {e}"))?;
    let src = raw.data.as_f32();
    let data = grid.average(|i, _| src[i]);
    Ok((data, ow, oh))
}

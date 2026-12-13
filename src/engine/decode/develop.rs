//! Camera RAW ingestion: metadata probes and the develop paths (full
//! resolution, CFA demosaic, and the fast binning path for proxies).

use std::path::Path;

use anyhow::{Result, anyhow};
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawimage::RawPhotometricInterpretation;
use rawler::{Orientation, RawImageData};

use super::color::{self, Mat3};
use super::geometry::orient_in_place;
use super::{SourceImage, SourceInfo, tiff_software};

/// Shutter, aperture and ISO from the raw file's EXIF, when all three exist.
fn raw_exposure(src: &rawler::rawsource::RawSource) -> Option<[f64; 3]> {
    let dec = rawler::get_decoder(src).ok()?;
    let exif = dec
        .raw_metadata(src, &rawler::decoders::RawDecodeParams::default())
        .ok()?
        .exif;
    let ratio = |r: rawler::formats::tiff::Rational| (r.d != 0).then(|| r.n as f64 / r.d as f64);
    let t = exif.exposure_time.and_then(ratio)?;
    let n = exif.fnumber.and_then(ratio)?;
    let iso = exif
        .iso_speed_ratings
        .map(f64::from)
        .or(exif.iso_speed.map(f64::from))?;
    (t > 0.0 && n > 0.0 && iso > 0.0).then_some([t, n, iso])
}

fn camera_matrix(raw: &rawler::RawImage) -> Mat3 {
    use rawler::imgop::xyz::Illuminant;
    let found = raw.color_matrix_find_first([
        Illuminant::D65,
        Illuminant::D55,
        Illuminant::Daylight,
        Illuminant::D50,
        Illuminant::D75,
        Illuminant::Flash,
        Illuminant::A,
    ]);
    let xyz2cam: Mat3 = match found {
        Some((_, m)) if m.len() >= 9 => [
            [m[0] as f64, m[1] as f64, m[2] as f64],
            [m[3] as f64, m[4] as f64, m[5] as f64],
            [m[6] as f64, m[7] as f64, m[8] as f64],
        ],
        _ => color::mat_inv(&color::rgb_to_xyz(&color::SRGB)),
    };
    // rgb (Melissa) -> cam, rows normalised so that RGB white maps to camera white.
    let mut rgb2cam = color::mat_mul(&xyz2cam, &color::rgb_to_xyz(&color::MELISSA));
    for row in rgb2cam.iter_mut() {
        let s: f64 = row.iter().sum();
        if s.abs() > 1e-9 {
            for v in row.iter_mut() {
                *v /= s;
            }
        }
    }
    color::mat_inv(&rgb2cam)
}

pub(super) fn load_raw(
    path: &Path,
    bytes: Vec<u8>,
    max_long_edge: Option<usize>,
) -> Result<SourceImage> {
    let src = rawler::rawsource::RawSource::new_from_shared_vec(std::sync::Arc::new(bytes))
        .with_path(path);
    let mut raw = rawler::decode(&src, &rawler::decoders::RawDecodeParams::default())
        .map_err(|e| anyhow!("{}: {e}", path.display()))?;
    let cam2mel = camera_matrix(&raw);
    let wb = if raw.wb_coeffs[0].is_nan() || raw.wb_coeffs[1] <= 0.0 {
        [1.0, 1.0, 1.0]
    } else {
        let g = raw.wb_coeffs[1];
        [raw.wb_coeffs[0] / g, 1.0, raw.wb_coeffs[2] / g]
    };
    let info = SourceInfo {
        make: raw.clean_make.clone(),
        model: raw.clean_model.clone(),
        full_width: raw.width,
        full_height: raw.height,
        exposure: raw_exposure(&src),
        linear_raw: matches!(raw.photometric, RawPhotometricInterpretation::LinearRaw),
        software: tiff_software(&mut src.reader()).unwrap_or_default(),
        icc_trc: false,
    };

    let fast = matches!(&raw.photometric, RawPhotometricInterpretation::Cfa(c) if c.cfa.is_rgb())
        && raw.cpp == 1;
    let (mut data, mut w, mut h) = match max_long_edge {
        Some(m) if fast => bin_cfa(&mut raw, m)?,
        // Demosaiced (LinearRaw) scanner DNGs bin straight from the integer
        // samples; CFA and everything else fall through to the full develop.
        _ => match develop_linear_raw(&raw, max_long_edge)? {
            Some(r) => r,
            None => develop_full(&mut raw)?,
        },
    };
    let orient = raw.orientation;
    orient_in_place(&mut data, &mut w, &mut h, orient);
    let mut info = info;
    if matches!(
        orient,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Transpose
            | Orientation::Transverse
    ) {
        std::mem::swap(&mut info.full_width, &mut info.full_height);
    }
    Ok(SourceImage {
        width: w,
        height: h,
        data,
        to_melissa: color::to_f32(&cam2mel),
        as_shot_wb: wb,
        is_raw: true,
        info,
    })
}

/// Full-resolution develop: our own demosaic for Bayer (RCD-style, see
/// `demosaic.rs`) and rawler's Markesteijn for X-Trans, where rawler's
/// develop would use PPG and bilinear; anything else goes through rawler.
fn develop_full(raw: &mut rawler::RawImage) -> Result<(Vec<[f32; 3]>, usize, usize)> {
    if let Some(r) = develop_linear_raw(raw, None)? {
        return Ok(r);
    }
    match develop_cfa(raw)? {
        Some(r) => Ok(r),
        None => develop_rawler(raw),
    }
}

/// Pixels with their width and height.
type Pixels = (Vec<[f32; 3]>, usize, usize);

fn develop_cfa(raw: &mut rawler::RawImage) -> Result<Option<Pixels>> {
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

/// Fast path for demosaiced (LinearRaw) scanner DNGs: crop and black/white
/// scaling straight from the integer samples, with an optional direct
/// block-average for proxies — no full-frame `f32` conversion at all.
fn develop_linear_raw(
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

fn develop_rawler(raw: &rawler::RawImage) -> Result<(Vec<[f32; 3]>, usize, usize)> {
    let dev = RawDevelop::new_with(&[
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::FujiRotate,
        ProcessingStep::CropActiveArea,
        ProcessingStep::CropDefault,
    ]);
    let inter = dev
        .develop_intermediate(raw)
        .map_err(|e| anyhow!("develop: {e}"))?;
    Ok(match inter {
        Intermediate::ThreeColor(px) => (px.data, px.width, px.height),
        Intermediate::FourColor(px) => (
            px.data
                .iter()
                .map(|p| [p[0], (p[1] + p[3]) * 0.5, p[2]])
                .collect(),
            px.width,
            px.height,
        ),
        Intermediate::Monochrome(px) => (
            px.data.iter().map(|&v| [v, v, v]).collect(),
            px.width,
            px.height,
        ),
    })
}

/// The CFA pattern cell as (colour index, blacklevel index), see
/// `rawler`'s `correct_blacklevel_cfa`.
struct CfaGrid<'a> {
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
fn bin_cfa(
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

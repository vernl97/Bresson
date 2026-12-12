//! Camera RAW ingestion: metadata probes and the develop paths (full
//! resolution, CFA demosaic, and the fast binning path for proxies).

use std::path::Path;

use anyhow::{Result, anyhow};
use rawler::Orientation;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawimage::RawPhotometricInterpretation;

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
        _ => develop_full(&raw)?,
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
fn develop_full(raw: &rawler::RawImage) -> Result<(Vec<[f32; 3]>, usize, usize)> {
    match develop_cfa(raw)? {
        Some(r) => Ok(r),
        None => develop_rawler(raw),
    }
}

/// Pixels with their width and height.
type Pixels = (Vec<[f32; 3]>, usize, usize);

fn develop_cfa(raw: &rawler::RawImage) -> Result<Option<Pixels>> {
    use rawler::imgop::sensor::{Demosaic, SensorType};
    use rawler::imgop::{Dim2, Point, Rect};
    let RawPhotometricInterpretation::Cfa(config) = &raw.photometric else {
        return Ok(None);
    };
    if raw.cpp != 1 || !config.cfa.is_rgb() || raw.fuji_rotation_width.is_some() {
        return Ok(None);
    }
    let mut raw = raw.clone();
    raw.apply_scaling().map_err(|e| anyhow!("scaling: {e}"))?;
    let (w, h) = (raw.width, raw.height);
    let data = raw.data.as_f32();
    let roi = raw
        .active_area
        .unwrap_or(Rect::new(Point::new(0, 0), Dim2::new(w, h)));
    let (rx, ry, rw, rh) = (
        roi.p.x,
        roi.p.y,
        roi.d.w.min(w - roi.p.x),
        roi.d.h.min(h - roi.p.y),
    );
    let mut out = match config.sensor {
        SensorType::Bayer => {
            let m: Vec<f32> = (0..rh)
                .flat_map(|y| data[(ry + y) * w + rx..][..rw].iter().copied())
                .collect();
            let cfa = &config.cfa;
            crate::engine::demosaic::rcd(&m, rw, rh, |r, c| cfa.color_at(ry + r, rx + c).min(2))
        }
        SensorType::Xtrans => {
            use rawler::imgop::sensor::xtrans::markesteijn::XTransMarkesteijnDemosaic;
            let pixels = rawler::pixarray::PixF32::new_with(data.into_owned(), w, h);
            XTransMarkesteijnDemosaic::new_pass_1()
                .demosaic(
                    &pixels,
                    &config.cfa,
                    &config.colors,
                    Rect::new(Point::new(rx, ry), Dim2::new(rw, rh)),
                )
                .data
        }
    };
    // Default crop, relative to the active area (as rawler's develop does).
    let (mut ow, mut oh) = (rw, rh);
    if let Some(mut crop) = raw.crop_area.or(raw.active_area) {
        if let Some(a) = &raw.active_area {
            crop = crop.adapt(a);
        }
        let (cx, cy) = (crop.p.x.min(ow), crop.p.y.min(oh));
        let (cw, ch) = (crop.d.w.min(ow - cx), crop.d.h.min(oh - cy));
        if (cw, ch) != (ow, oh) && cw > 0 && ch > 0 {
            out = (0..ch)
                .flat_map(|y| out[(cy + y) * ow + cx..][..cw].iter().copied())
                .collect();
            (ow, oh) = (cw, ch);
        }
    }
    Ok(Some((out, ow, oh)))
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

/// Fast proxy path: black/white scaling then per-colour block averaging of the
/// CFA mosaic (no demosaic).
fn bin_cfa(
    raw: &mut rawler::RawImage,
    max_long_edge: usize,
) -> Result<(Vec<[f32; 3]>, usize, usize)> {
    raw.apply_scaling().map_err(|e| anyhow!("scaling: {e}"))?;
    let cfa = match &raw.photometric {
        RawPhotometricInterpretation::Cfa(c) => c.cfa.clone(),
        _ => unreachable!(),
    };
    let src = raw.data.as_f32();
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
    let rw = raw.width;
    use rayon::prelude::*;
    let data: Vec<[f32; 3]> = (0..oh)
        .into_par_iter()
        .flat_map_iter(|by| {
            let src = &src;
            let cfa = &cfa;
            (0..ow).map(move |bx| {
                let mut sum = [0.0f32; 3];
                let mut cnt = [0u32; 3];
                for yy in 0..block {
                    let row = y0 + by * block + yy;
                    let base = row * rw;
                    for xx in 0..block {
                        let col = x0 + bx * block + xx;
                        let c = cfa.color_at(row, col).min(3);
                        let c = if c == 3 { 1 } else { c };
                        sum[c] += src[base + col];
                        cnt[c] += 1;
                    }
                }
                [0, 1, 2].map(|c| {
                    if cnt[c] > 0 {
                        sum[c] / cnt[c] as f32
                    } else {
                        0.0
                    }
                })
            })
        })
        .collect();
    Ok((data, ow, oh))
}

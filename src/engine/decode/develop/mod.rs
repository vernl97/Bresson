//! Camera RAW ingestion: metadata probes and the develop paths (full
//! resolution, CFA demosaic, and the fast binning path for proxies).

mod cfa;
mod linear;
mod probe;

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use rawler::Orientation;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::rawimage::RawPhotometricInterpretation;

use super::color;
use super::geometry::orient_in_place;
use super::{SourceImage, SourceInfo, tiff_software};

use self::cfa::{bin_cfa, develop_cfa};
use self::linear::develop_linear_raw;
use self::probe::{camera_matrix, raw_exposure};

/// Pixels with their width and height.
type Pixels = (Vec<[f32; 3]>, usize, usize);

pub(super) fn load_raw(path: &Path, max_long_edge: Option<usize>) -> Result<SourceImage> {
    // `RawSource::new` memory-maps the file: no whole-file copy into the heap.
    // Fall back to a sequential read where mmap is not available.
    let src = rawler::rawsource::RawSource::new(path)
        .or_else(|_| {
            std::fs::read(path).map(|b| {
                rawler::rawsource::RawSource::new_from_shared_vec(std::sync::Arc::new(b))
                    .with_path(path)
            })
        })
        .with_context(|| format!("read {}", path.display()))?;
    let params = rawler::decoders::RawDecodeParams::default();
    // One decoder for both the image and its metadata probe.
    let decoder = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rawler::global_loader().get_decoder(&src)
    }))
    .map_err(|_| anyhow!("{}: decoder panicked", path.display()))?
    .map_err(|e| anyhow!("{}: {e}", path.display()))?;
    let mut raw = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decoder.raw_image(&src, &params, false)
    }))
    .map_err(|_| anyhow!("{}: decoder panicked", path.display()))?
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
        exposure: raw_exposure(decoder.as_ref(), &src),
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

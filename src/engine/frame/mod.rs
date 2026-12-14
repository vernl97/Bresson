//! Automatic frame detection: finds the exposed image inside the film rebate
//! and the holder mask, and the angle that squares it up. Lab scanners
//! (Frontier, Noritsu) crop every frame this way. The plugin leaves cropping
//! to Lightroom, so there is no Lua counterpart.

use rayon::prelude::*;

use super::decode::{self, SourceImage};
use super::settings::Settings;

mod roll;
#[cfg(test)]
mod tests;

use roll::angle;
pub use roll::{RollShapes, fit_aspect, is_landscape, roll_shapes, settle};

/// Long edge of the detection buffer.
const SIZE: usize = 600;
/// A line belongs to the border when at least this share of it is border,
const LINE_BORDER: f32 = 0.5;
/// or this share is holder or light past the film, which no image area
/// looks like (a tilted holder edge only covers part of a line).
const LINE_OUTSIDE: f32 = 0.25;
/// The image starts after this many image lines in a row, so a thin gap
/// between holder and rebate isn't taken for the image.
const IMAGE_RUN: usize = 6;
/// Unexposed rebate is flat: across a line its density varies far less
/// than thin shadow areas of the image, which can be as clear as the base.
const REBATE_MAX_SD: f32 = 0.03;
/// No side may lose more than this (percent).
const MAX_INSET: f32 = 40.0;
/// Extra inset on each detected side so no rebate edge stays visible (percent).
const SAFETY: f32 = 1.0;
const MAX_ANGLE: f32 = 5.0;

/// Proposed geometry, in the units of `Settings::crop` and `Settings::straighten`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detected {
    pub crop: [f32; 4],
    pub straighten: f32,
}

/// Detect the frame of `src` after its quarter turns and flip. `base` is the
/// film base in source space (`pipeline::resolve_base`). Returns `None` when
/// no plausible frame is found.
pub fn detect(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Option<Detected> {
    let (d, w, h) = decode::downscale(&src.data, src.width, src.height, SIZE);
    let (d, w, h) = if s.rotation.is_multiple_of(4) && !s.flip_h {
        (d, w, h)
    } else {
        decode::rotate_flip(&d, w, h, s.rotation, s.flip_h)
    };
    if w < 32 || h < 32 {
        return None;
    }
    let px: Vec<Px> = d.par_iter().map(|p| classify(*p, base)).collect();
    let mask: Vec<bool> = px.par_iter().map(|p| p.class != Class::Image).collect();
    let angle = angle(&mask, w, h);
    let (px, w, h) = if angle != 0.0 {
        let (d, w, h) = decode::straighten(&d, w, h, angle);
        (d.par_iter().map(|p| classify(*p, base)).collect(), w, h)
    } else {
        (px, w, h)
    };
    let mut crop = insets(&px, w, h)?;
    if let Some(k) = s.crop_aspect.ratio(w as f32 / h as f32) {
        crop = fit_aspect(crop, w as f32 / h as f32, k);
    }
    Some(Detected {
        crop,
        straighten: angle,
    })
}

/// Film rebate (close to the base colour), light through sprocket holes or
/// past the film (brighter than the base) or the holder. The holder is
/// opaque in at least one channel: below 5 % of the base, where even the
/// densest image areas of real scans stay above about 9 %.
fn classify(p: [f32; 3], base: [f32; 3]) -> Px {
    let r: [f32; 3] = std::array::from_fn(|c| p[c] / base[c].max(1e-4));
    let m = (r[0] + r[1] + r[2]) / 3.0;
    let class = if m >= 1.2 || r.iter().fold(f32::MAX, |a, &b| a.min(b)) < 0.05 {
        Class::Outside
    } else if m > 0.85 && r.iter().all(|v| (v - m).abs() < 0.12 * m) {
        Class::Rebate
    } else {
        Class::Image
    };
    Px { class, m }
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Image,
    /// Close to the film base colour.
    Rebate,
    /// Holder, or light past the film.
    Outside,
}

#[derive(Clone, Copy)]
struct Px {
    class: Class,
    /// Mean transmission relative to the base.
    m: f32,
}

#[cfg(test)]
fn is_border(p: [f32; 3], base: [f32; 3]) -> bool {
    classify(p, base).class != Class::Image
}

/// Whether row `y` (`horizontal`) or column `y` is border, judged across
/// the middle half of the other axis: mostly border pixels, and when those
/// are mostly rebate-coloured, flat like real rebate.
fn line_border(px: &[Px], w: usize, h: usize, horizontal: bool, y: usize) -> bool {
    let n = if horizontal { w } else { h };
    let at = |x: usize| {
        if horizontal {
            px[y * w + x]
        } else {
            px[x * w + y]
        }
    };
    let (a, b) = (n / 4, n * 3 / 4);
    let (mut border, mut rebate, mut sum, mut sum2) = (0usize, 0usize, 0.0f32, 0.0f32);
    let len = (b - a).max(1) as f32;
    for x in a..b {
        let p = at(x);
        match p.class {
            Class::Image => {}
            Class::Outside => border += 1,
            Class::Rebate => {
                border += 1;
                rebate += 1;
                sum += p.m;
                sum2 += p.m * p.m;
            }
        }
    }
    if (border - rebate) as f32 >= LINE_OUTSIDE * len {
        return true;
    }
    if (border as f32) < LINE_BORDER * len {
        return false;
    }
    if rebate * 2 < border {
        return true;
    }
    let mean = sum / rebate as f32;
    (sum2 / rebate as f32 - mean * mean).max(0.0).sqrt() < REBATE_MAX_SD
}

/// Insets in percent [left, top, right, bottom].
fn insets(px: &[Px], w: usize, h: usize) -> Option<[f32; 4]> {
    // (line count, horizontal lines?, scan from the far side?)
    let sides = [
        (w, false, false),
        (h, true, false),
        (w, false, true),
        (h, true, true),
    ];
    let mut out = [0.0f32; 4];
    for (k, &(n, horizontal, rev)) in sides.iter().enumerate() {
        // First line where a run of image lines starts.
        let limit = (n as f32 * MAX_INSET / 100.0) as usize;
        // Overlapping lookahead runs ask about the same lines several times.
        let mut cache: Vec<Option<bool>> = vec![None; (limit + IMAGE_RUN).min(n)];
        let mut line = |i: usize| {
            if let Some(v) = cache[i] {
                return v;
            }
            let line = if rev { n - 1 - i } else { i };
            let v = line_border(px, w, h, horizontal, line);
            cache[i] = Some(v);
            v
        };
        let edge = (0..=limit).find(|&i| (i..i + IMAGE_RUN).all(|j| j < n && !line(j)))?;
        out[k] = if edge == 0 {
            0.0
        } else {
            edge as f32 / n as f32 * 100.0 + SAFETY
        };
    }
    let keep = (100.0 - out[0] - out[2]) * (100.0 - out[1] - out[3]) / 1e4;
    (keep >= 0.3).then_some(out)
}

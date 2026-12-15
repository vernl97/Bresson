//! Spot healing: dust and scratches copied over from a clean part of the frame.
//!
//! Works on the source pixels, before any geometry, so a spot stays on its speck
//! through rotation, straightening and cropping, and the same spots apply to a
//! proxy and to a full-resolution export. Pixels are blended in log (density), and
//! the source patch is taken whole pixels away so its grain stays sharp.

use std::f32::consts::{PI, TAU};

use rayon::prelude::*;

use super::look;
use super::settings::{HealMode, HealSpot};

mod rim;
mod source;
mod stroke;

#[cfg(test)]
mod tests;

use rim::{RimView, accumulate};
pub use source::find_source;
pub use stroke::{Polyline, resample};

/// Where the feather starts, as a fraction of the radius.
pub(super) const FEATHER: f32 = 0.8;
/// Smallest radius healed, in pixels: a spot on a small proxy still covers something.
pub(super) const MIN_RADIUS: f32 = 1.0;

pub(super) fn log_px(p: [f32; 3]) -> [f32; 3] {
    p.map(|v| v.max(1e-5).ln())
}

/// Log of the pixel at (x, y), edges repeated, from a raw frame pointer.
pub(super) fn log_at_ptr(d: *const [f32; 3], w: usize, h: usize, x: isize, y: isize) -> [f32; 3] {
    let (x, y) = (x.clamp(0, w as isize - 1), y.clamp(0, h as isize - 1));
    // SAFETY: caller passes a frame pointer valid for `w * h` pixels and the
    // coordinates are just clamped into that frame.
    unsafe { log_px(*d.add(y as usize * w + x as usize)) }
}

/// Log of the bilinear sample at (x, y), edges repeated.
pub(super) fn log_bilinear(d: &[[f32; 3]], w: usize, h: usize, x: f32, y: f32) -> [f32; 3] {
    let (x, y) = (x.clamp(0.0, w as f32 - 1.0), y.clamp(0.0, h as f32 - 1.0));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, e) = (
        d[y0 * w + x0],
        d[y0 * w + x1],
        d[y1 * w + x0],
        d[y1 * w + x1],
    );
    log_px([0, 1, 2].map(|k| {
        (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + e[k] * fx) * fy
    }))
}

/// A copy of `data` with `spots` healed in order, so a spot sees the ones before it.
pub fn apply(data: &[[f32; 3]], w: usize, h: usize, spots: &[HealSpot]) -> Vec<[f32; 3]> {
    let mut out = data.to_vec();
    apply_in_place(&mut out, w, h, spots);
    out
}

/// [`apply`] on a buffer the caller already owns: no full-frame copy.
pub fn apply_in_place(out: &mut [[f32; 3]], w: usize, h: usize, spots: &[HealSpot]) {
    if w == 0 || h == 0 {
        return;
    }
    let data: &mut [[f32; 3]] = out;
    for spot in spots {
        if spot.path.len() > 1 {
            stroke::heal_stroke(data, w, h, spot);
        } else {
            heal_spot(data, w, h, spot);
        }
    }
}

/// Seamless cloning on a disc: the source patch plus the harmonic function that takes
/// the patch to the frame around its rim. On a disc that function is the Poisson
/// integral of the rim's differences, so no solver is needed. The difference is taken
/// just outside the disc, where the defect isn't.
fn heal_spot(out: &mut [[f32; 3]], w: usize, h: usize, spot: &HealSpot) {
    let r = (spot.radius * w.max(h) as f32).max(MIN_RADIUS);
    let c = spot.points()[0];
    let (cx, cy) = (c[0] * w as f32 - 0.5, c[1] * h as f32 - 0.5);
    let ox = ((spot.from[0] - spot.at[0]) * w as f32).round() as isize;
    let oy = ((spot.from[1] - spot.at[1]) * h as f32).round() as isize;
    let opacity = (spot.opacity / 100.0).clamp(0.0, 1.0);
    if (ox == 0 && oy == 0) || opacity <= 0.0 {
        return;
    }
    if cx + r < 0.0 || cy + r < 0.0 || cx - r > w as f32 - 1.0 || cy - r > h as f32 - 1.0 {
        return;
    }
    let x0 = ((cx - r).floor().max(0.0)) as usize;
    let x1 = ((cx + r).ceil() as isize).clamp(0, w as isize - 1) as usize;
    let y0 = ((cy - r).floor().max(0.0)) as usize;
    let y1 = ((cy + r).ceil() as isize).clamp(0, h as isize - 1) as usize;
    if x0 > x1 || y0 > y1 {
        return;
    }
    let matched = spot.mode == HealMode::Heal;
    let n = ((r * PI / 2.0) as usize).clamp(24, 96);
    let (fx, fy) = (ox as f32, oy as f32);
    // Fixed-size planar rim scratch: no per-spot allocation.
    let mut rx = [0.0f32; 96];
    let mut ry = [0.0f32; 96];
    let mut rd = [[0.0f32; 96]; 3];
    let mut raw = [[0.0f32; 3]; 96];
    {
        let frame: &[[f32; 3]] = out;
        for k in 0..n {
            let a = TAU * k as f32 / n as f32;
            let (ux, uy) = (a.cos(), a.sin());
            rx[k] = ux;
            ry[k] = uy;
            let mut d = [0.0f32; 3];
            for rr in [r + 0.5, r + 1.5] {
                let (x, y) = (cx + ux * rr, cy + uy * rr);
                let dst = log_bilinear(frame, w, h, x, y);
                let src = log_bilinear(frame, w, h, x + fx, y + fy);
                for c in 0..3 {
                    d[c] += (dst[c] - src[c]) / 2.0;
                }
            }
            raw[k] = d;
        }
        for k in 0..n {
            let (a, b, c) = (raw[(k + n - 1) % n], raw[k], raw[(k + 1) % n]);
            for i in 0..3 {
                rd[i][k] = (a[i] + b[i] + c[i]) / 3.0;
            }
        }
    }
    let rim = RimView {
        x: &rx[..n],
        y: &ry[..n],
        d: [&rd[0][..n], &rd[1][..n], &rd[2][..n]],
    };
    let base = out.as_mut_ptr() as usize;
    // The source reads and healed pixels are disjoint when their boxes do,
    // so each row can be written in place without a patch copy.
    let sx0 = ((x0 as i64 + ox as i64).clamp(0, w as i64 - 1)) as usize;
    let sx1 = ((x1 as i64 + ox as i64).clamp(0, w as i64 - 1)) as usize;
    let sy0 = ((y0 as i64 + oy as i64).clamp(0, h as i64 - 1)) as usize;
    let sy1 = ((y1 as i64 + oy as i64).clamp(0, h as i64 - 1)) as usize;
    let disjoint = sx1 < x0 || sx0 > x1 || sy1 < y0 || sy0 > y1;
    let heal_px = |x: usize, y: usize| -> Option<(usize, [f32; 3])> {
        let p = [(x as f32 - cx) / r, (y as f32 - cy) / r];
        let rho2 = p[0] * p[0] + p[1] * p[1];
        if rho2 >= 1.0 {
            return None;
        }
        let t = ((1.0 - rho2.sqrt()) / (1.0 - FEATHER)).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t) * opacity;
        let (diff, sum) = if matched {
            accumulate(&rim, p[0], p[1], 1.0 - rho2, 1e-6)
        } else {
            ([0.0f32; 3], 1.0)
        };
        let frame = base as *const [f32; 3];
        let dst = log_px(unsafe { *frame.add(y * w + x) });
        let src = log_at_ptr(
            frame,
            w,
            h,
            (x as isize).saturating_add(ox),
            (y as isize).saturating_add(oy),
        );
        let v = [0, 1, 2]
            .map(|c| (dst[c] * (1.0 - weight) + (src[c] + diff[c] / sum.max(1e-6)) * weight).exp());
        Some((y * w + x, v))
    };
    if disjoint {
        (y0..=y1).into_par_iter().for_each(|y| {
            for x in x0..=x1 {
                if let Some((k, v)) = heal_px(x, y) {
                    // SAFETY: this row owns its pixels, the source box is
                    // disjoint from the target box and each `x` is visited once.
                    unsafe { *(base as *mut [f32; 3]).add(k) = v };
                }
            }
        });
    } else {
        let patch: Vec<(u32, [f32; 3])> = (y0..=y1)
            .into_par_iter()
            .flat_map_iter(|y| {
                let heal_px = &heal_px;
                (x0..=x1).filter_map(move |x| heal_px(x, y).map(|(k, v)| (k as u32, v)))
            })
            .collect();
        for (k, v) in patch {
            // SAFETY: indices come from `y * w + x` inside the frame.
            unsafe { *(base as *mut [f32; 3]).add(k as usize) = v };
        }
    }
}

/// How much each pixel stands out from its surroundings: what Visualize Spots shows.
/// Fine detail minus a wider blur, in the negative's density.
pub fn spot_map(density: &[[f32; 3]], w: usize, h: usize) -> Vec<f32> {
    let fine = look::gaussian_blur_3(density, w, h, 1.0);
    let wide = look::gaussian_blur_3(density, w, h, 2.5);
    fine.par_iter()
        .zip(wide.par_iter())
        .map(|(a, b)| ((a[0] - b[0]) + (a[1] - b[1]) + (a[2] - b[2])).abs() / 3.0)
        .collect()
}

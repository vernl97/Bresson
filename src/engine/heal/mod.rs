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

mod stroke;

#[cfg(test)]
mod tests;

use stroke::thin;
pub use stroke::{Polyline, resample};

/// Where the feather starts, as a fraction of the radius.
pub(super) const FEATHER: f32 = 0.8;
/// Smallest radius healed, in pixels: a spot on a small proxy still covers something.
pub(super) const MIN_RADIUS: f32 = 1.0;

pub(super) fn log_px(p: [f32; 3]) -> [f32; 3] {
    p.map(|v| v.max(1e-5).ln())
}

/// Log of the pixel at (x, y), edges repeated.
pub(super) fn log_at(d: &[[f32; 3]], w: usize, h: usize, x: isize, y: isize) -> [f32; 3] {
    let (x, y) = (x.clamp(0, w as isize - 1), y.clamp(0, h as isize - 1));
    log_px(d[y as usize * w + x as usize])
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
    let matched = spot.mode == HealMode::Heal;
    let n = ((r * PI / 2.0) as usize).clamp(24, 96);
    let rim: Vec<[f32; 2]> = (0..n)
        .map(|k| {
            let a = TAU * k as f32 / n as f32;
            [a.cos(), a.sin()]
        })
        .collect();
    let (fx, fy) = (ox as f32, oy as f32);
    let raw: Vec<[f32; 3]> = rim
        .iter()
        .map(|u| {
            let mut d = [0.0f32; 3];
            for rr in [r + 0.5, r + 1.5] {
                let (x, y) = (cx + u[0] * rr, cy + u[1] * rr);
                let dst = log_bilinear(out, w, h, x, y);
                let src = log_bilinear(out, w, h, x + fx, y + fy);
                for c in 0..3 {
                    d[c] += (dst[c] - src[c]) / 2.0;
                }
            }
            d
        })
        .collect();
    let rim_diff: Vec<[f32; 3]> = (0..n)
        .map(|k| {
            let (a, b, c) = (raw[(k + n - 1) % n], raw[k], raw[(k + 1) % n]);
            [0, 1, 2].map(|i| (a[i] + b[i] + c[i]) / 3.0)
        })
        .collect();

    let x0 = ((cx - r).floor().max(0.0)) as usize;
    let x1 = ((cx + r).ceil() as isize).clamp(0, w as isize - 1) as usize;
    let y0 = ((cy - r).floor().max(0.0)) as usize;
    let y1 = ((cy + r).ceil() as isize).clamp(0, h as isize - 1) as usize;
    if x0 > x1 || y0 > y1 {
        return;
    }
    let frame: &[[f32; 3]] = out;
    let patch: Vec<(usize, [f32; 3])> = (y0..=y1)
        .into_par_iter()
        .flat_map_iter(|y| {
            let (rim, rim_diff) = (&rim, &rim_diff);
            (x0..=x1).filter_map(move |x| {
                let p = [(x as f32 - cx) / r, (y as f32 - cy) / r];
                let rho2 = p[0] * p[0] + p[1] * p[1];
                if rho2 >= 1.0 {
                    return None;
                }
                let t = ((1.0 - rho2.sqrt()) / (1.0 - FEATHER)).clamp(0.0, 1.0);
                let weight = t * t * (3.0 - 2.0 * t) * opacity;
                let mut diff = [0.0f32; 3];
                let mut sum = 1.0f32;
                if matched {
                    sum = 0.0;
                    for (u, d) in rim.iter().zip(rim_diff) {
                        let (ex, ey) = (u[0] - p[0], u[1] - p[1]);
                        let kernel = (1.0 - rho2) / (ex * ex + ey * ey + 1e-6);
                        sum += kernel;
                        for c in 0..3 {
                            diff[c] += kernel * d[c];
                        }
                    }
                }
                let dst = log_px(frame[y * w + x]);
                let src = log_at(frame, w, h, x as isize + ox, y as isize + oy);
                let v = [0, 1, 2].map(|c| {
                    (dst[c] * (1.0 - weight) + (src[c] + diff[c] / sum.max(1e-6)) * weight).exp()
                });
                Some((y * w + x, v))
            })
        })
        .collect();
    for (k, v) in patch {
        out[k] = v;
    }
}

/// Distance from `p` to the segment `a`–`b`.
/// The best place to copy a spot from: of the places around it where the spot (its
/// disc, or for a painted stroke its whole shape, `path` relative to `at`) lies fully
/// inside the frame and in `allowed` (normalised source coordinates) without
/// touching itself, the one whose surroundings match the spot's in shape and that
/// holds no defect of its own. Returns the new `from`.
pub fn find_source(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    at: [f32; 2],
    path: &[[f32; 2]],
    radius: f32,
    allowed: &dyn Fn([f32; 2]) -> bool,
) -> [f32; 2] {
    let r = (radius * w.max(h) as f32).max(1.5);
    let (cx, cy) = (at[0] * w as f32 - 0.5, at[1] * h as f32 - 0.5);
    let to_uv = |x: f32, y: f32| [(x + 0.5) / w as f32, (y + 0.5) / h as f32];
    // The stroke's centre line in pixels, relative to `at`.
    let rel: Vec<[f32; 2]> = if path.len() > 1 {
        path.iter()
            .map(|o| [o[0] * w as f32, o[1] * h as f32])
            .collect()
    } else {
        vec![
            path.first()
                .map_or([0.0; 2], |o| [o[0] * w as f32, o[1] * h as f32]),
        ]
    };
    let stroke = rel.len() > 1;
    let line = Polyline::new(rel.clone(), 2.5 * r + 1.0);

    // Sample points: alternating rings around the disc, and a sunflower inside it;
    // for a stroke, rings around brush circles along it, and points on its line.
    const POINTS: usize = 32;
    let ring = |c: [f32; 2], k: usize| {
        let a = TAU * k as f32 / POINTS as f32;
        let rr = r * if k.is_multiple_of(2) { 1.15 } else { 1.5 };
        (c[0] + a.cos() * rr, c[1] + a.sin() * rr, rr)
    };
    let (around, inside): (Vec<_>, Vec<_>) = if stroke {
        let centres = resample(&rel, r / 2.0);
        let around: Vec<(f32, f32)> = centres
            .iter()
            .flat_map(|&c| (0..POINTS).map(move |k| ring(c, k)))
            .filter(|&(x, y, rr)| line.dist([x, y]) >= rr * 0.97)
            .map(|(x, y, _)| (x, y))
            .collect();
        let inside: Vec<(f32, f32)> = centres.iter().map(|c| (c[0], c[1])).collect();
        (thin(&around, 96), thin(&inside, POINTS))
    } else {
        let c = rel[0];
        let around = (0..POINTS)
            .map(|k| {
                let (x, y, _) = ring(c, k);
                (x, y)
            })
            .collect();
        let inside = (0..POINTS)
            .map(|k| {
                let a = k as f32 * 2.399_963;
                let rr = r * 0.9 * ((k as f32 + 0.5) / POINTS as f32).sqrt();
                (c[0] + a.cos() * rr, c[1] + a.sin() * rr)
            })
            .collect();
        (around, inside)
    };
    let sample = |x: f32, y: f32, pts: &[(f32, f32)]| -> Vec<[f32; 3]> {
        pts.iter()
            .map(|(dx, dy)| log_bilinear(data, w, h, x + dx, y + dy))
            .collect()
    };
    let spread = |v: &[[f32; 3]]| -> f32 {
        (0..3)
            .map(|c| {
                let m = v.iter().map(|p| p[c]).sum::<f32>() / v.len() as f32;
                v.iter().map(|p| (p[c] - m).powi(2)).sum::<f32>() / v.len() as f32
            })
            .sum()
    };
    let target = sample(cx, cy, &around);

    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &rel {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let in_frame = |x: f32, y: f32| {
        x + lo[0] - r >= 0.0
            && y + lo[1] - r >= 0.0
            && x + hi[0] + r <= w as f32 - 1.0
            && y + hi[1] + r <= h as f32 - 1.0
    };
    let probes = thin(&rel, 16);
    let in_allowed = |x: f32, y: f32| {
        probes.iter().all(|p| {
            [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)]
                .iter()
                .all(|(dx, dy)| allowed(to_uv(x + p[0] + dx, y + p[1] + dy)))
        })
    };
    // A stroke moved by (dx, dy) stays clear of itself.
    let shifted = thin(&resample(&rel, r / 2.0), 256);
    let clear = |dx: f32, dy: f32| {
        !stroke
            || shifted
                .iter()
                .all(|p| line.dist([p[0] + dx, p[1] + dy]) >= 2.5 * r)
    };
    let mut dists: Vec<f32> = [2.6f32, 3.2, 4.0, 5.5, 7.5, 10.0]
        .iter()
        .map(|d| d * r)
        .collect();
    if stroke {
        dists.extend([extent + 2.6 * r, extent * 1.5 + 3.0 * r]);
    }
    const ANGLES: usize = 16;
    let mut best: Option<(f32, f32, f32)> = None;
    let mut fallback: Option<(f32, f32)> = None;
    for (ring, dist) in dists.iter().enumerate() {
        for k in 0..ANGLES {
            let a = TAU * (k as f32 + ring as f32 * 0.5) / ANGLES as f32;
            let (dx, dy) = (a.cos() * dist, a.sin() * dist);
            let (x, y) = (cx + dx, cy + dy);
            if !in_frame(x, y) || !clear(dx, dy) {
                continue;
            }
            fallback.get_or_insert((x, y));
            if !in_allowed(x, y) {
                continue;
            }
            let ring_px = sample(x, y, &around);
            let diff: Vec<[f32; 3]> = ring_px
                .iter()
                .zip(&target)
                .map(|(a, b)| [a[0] - b[0], a[1] - b[1], a[2] - b[2]])
                .collect();
            let level = (0..3)
                .map(|c| (diff.iter().map(|d| d[c]).sum::<f32>() / diff.len() as f32).powi(2))
                .sum::<f32>();
            // More variation inside than around it: a defect, or an edge passing through.
            let defect = (spread(&sample(x, y, &inside)) - spread(&ring_px)).max(0.0);
            let score = spread(&diff) + 0.05 * level + defect + 1e-5 * dist / r;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, x, y));
            }
        }
    }
    if let Some((_, x, y)) = best {
        return to_uv(x, y);
    }
    if let Some((x, y)) = fallback {
        return to_uv(x, y);
    }
    // A spot too large to fit beside it: as far towards the frame's middle as it goes.
    let toward = |c: f32, size: usize| {
        let mid = (size as f32 - 1.0) / 2.0;
        let step = extent + 2.2 * r;
        if c < mid { c + step } else { c - step }.clamp(0.0, size as f32 - 1.0)
    };
    to_uv(toward(cx, w), toward(cy, h))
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

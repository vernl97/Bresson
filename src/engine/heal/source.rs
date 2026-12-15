//! Source search for a spot or stroke: score candidate offsets by how well
//! their surroundings match and how clean they are.

use std::f32::consts::TAU;

use rayon::prelude::*;

use super::log_bilinear;
use super::stroke::{Polyline, resample, thin};

fn sample_into(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    x: f32,
    y: f32,
    pts: &[(f32, f32)],
    out: &mut Vec<[f32; 3]>,
) {
    out.clear();
    for &(dx, dy) in pts {
        out.push(log_bilinear(data, w, h, x + dx, y + dy));
    }
}

type Scratch = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 3]>);

fn spread(v: &[[f32; 3]]) -> f32 {
    (0..3)
        .map(|c| {
            let m = v.iter().map(|p| p[c]).sum::<f32>() / v.len() as f32;
            v.iter().map(|p| (p[c] - m).powi(2)).sum::<f32>() / v.len() as f32
        })
        .sum()
}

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
    let c0 = rel[0];
    let centres = if stroke {
        resample(&rel, r / 2.0)
    } else {
        Vec::new()
    };
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &rel {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let probes = thin(&rel, 16);
    // A stroke moved by (dx, dy) stays clear of itself.
    let shifted = if stroke {
        thin(&centres, 256)
    } else {
        Vec::new()
    };
    let line = stroke.then(|| Polyline::new(rel, 2.5 * r + 1.0));

    // Sample points: alternating rings around the disc, and a sunflower inside it;
    // for a stroke, rings around brush circles along it, and points on its line.
    const POINTS: usize = 32;
    let ring = |c: [f32; 2], k: usize| {
        let a = TAU * k as f32 / POINTS as f32;
        let rr = r * if k.is_multiple_of(2) { 1.15 } else { 1.5 };
        (c[0] + a.cos() * rr, c[1] + a.sin() * rr, rr)
    };
    let (around, inside): (Vec<_>, Vec<_>) = if stroke {
        let line = line.as_ref().unwrap();
        let around: Vec<(f32, f32)> = centres
            .iter()
            .flat_map(|&c| (0..POINTS).map(move |k| ring(c, k)))
            .filter(|&(x, y, rr)| line.dist([x, y]) >= rr * 0.97)
            .map(|(x, y, _)| (x, y))
            .collect();
        let inside: Vec<(f32, f32)> = centres.iter().map(|c| (c[0], c[1])).collect();
        (thin(&around, 96), thin(&inside, POINTS))
    } else {
        let c = c0;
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
    let target: Vec<[f32; 3]> = around
        .iter()
        .map(|&(dx, dy)| log_bilinear(data, w, h, cx + dx, cy + dy))
        .collect();

    let in_frame = |x: f32, y: f32| {
        x + lo[0] - r >= 0.0
            && y + lo[1] - r >= 0.0
            && x + hi[0] + r <= w as f32 - 1.0
            && y + hi[1] + r <= h as f32 - 1.0
    };
    let in_allowed = |x: f32, y: f32| {
        probes.iter().all(|p| {
            [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)]
                .iter()
                .all(|(dx, dy)| allowed(to_uv(x + p[0] + dx, y + p[1] + dy)))
        })
    };
    let clear = |dx: f32, dy: f32| match &line {
        None => true,
        Some(line) => shifted
            .iter()
            .all(|p| line.dist([p[0] + dx, p[1] + dy]) >= 2.5 * r),
    };
    let mut dists: Vec<f32> = [2.6f32, 3.2, 4.0, 5.5, 7.5, 10.0]
        .iter()
        .map(|d| d * r)
        .collect();
    if stroke {
        dists.extend([extent + 2.6 * r, extent * 1.5 + 3.0 * r]);
    }
    const ANGLES: usize = 16;
    let mut fallback: Option<(f32, f32)> = None;
    let mut cands: Vec<(f32, f32, f32)> = Vec::new();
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
            cands.push((x, y, *dist));
        }
    }
    let scores: Vec<f32> = cands
        .par_iter()
        .map_init(
            || (Vec::new(), Vec::new(), Vec::new()),
            |(ring_px, inside_px, diff): &mut Scratch, cand: &(f32, f32, f32)| {
                let (x, y, dist) = *cand;
                sample_into(data, w, h, x, y, &around, ring_px);
                let diff = {
                    diff.clear();
                    for (a, b) in ring_px.iter().zip(&target) {
                        diff.push([a[0] - b[0], a[1] - b[1], a[2] - b[2]]);
                    }
                    &*diff
                };
                let level = (0..3)
                    .map(|c| (diff.iter().map(|d| d[c]).sum::<f32>() / diff.len() as f32).powi(2))
                    .sum::<f32>();
                // More variation inside than around it: a defect, or an edge passing through.
                sample_into(data, w, h, x, y, &inside, inside_px);
                let defect = (spread(inside_px) - spread(ring_px)).max(0.0);
                spread(diff) + 0.05 * level + defect + 1e-5 * dist / r
            },
        )
        .collect();
    let mut best: Option<(f32, f32, f32)> = None;
    for (cand, &score) in cands.iter().zip(&scores) {
        if best.is_none_or(|b| score < b.0) {
            best = Some((score, cand.0, cand.1));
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

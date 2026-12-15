//! Painted-stroke healing: the centre-line distance field ([`Polyline`]),
//! resampling, and seamless cloning along a stroke (`heal_stroke`).

use std::f32::consts::{PI, TAU};

use rayon::prelude::*;

use crate::engine::settings::{HealMode, HealSpot};

use super::rim::{self, Rim};
use super::{FEATHER, MIN_RADIUS, log_at_ptr, log_bilinear, log_px};

fn seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// A brush stroke's centre line, for the distance to it: its segments are
/// spread over a dense cell table (offsets into one segment array), so a long
/// stroke stays quick. Distances beyond `reach` come out as infinity or as
/// their true value, never less.
pub struct Polyline {
    pts: Vec<[f32; 2]>,
    cell: f32,
    gx0: i32,
    gy0: i32,
    nx: usize,
    ny: usize,
    offsets: Vec<u32>,
    segs: Vec<u32>,
}

/// Cap on cell-table size; a very long thin stroke with a small reach gets
/// larger cells rather than a huge sparse table.
const MAX_CELLS: usize = 1 << 18;

impl Polyline {
    pub fn new(pts: Vec<[f32; 2]>, reach: f32) -> Self {
        let mut cell = reach.max(4.0);
        if pts.is_empty() {
            return Self {
                pts,
                cell,
                gx0: 0,
                gy0: 0,
                nx: 0,
                ny: 0,
                offsets: vec![0],
                segs: Vec::new(),
            };
        }
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::MIN);
        let (mut min_y, mut max_y) = (f32::INFINITY, f32::MIN);
        for p in &pts {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
        let (gx0, gx1, gy0, gy1) = loop {
            let gx0 = ((min_x - reach) / cell).floor() as i32;
            let gx1 = ((max_x + reach) / cell).floor() as i32;
            let gy0 = ((min_y - reach) / cell).floor() as i32;
            let gy1 = ((max_y + reach) / cell).floor() as i32;
            let nx = (gx1 as i64 - gx0 as i64 + 1).max(0) as usize;
            let ny = (gy1 as i64 - gy0 as i64 + 1).max(0) as usize;
            let cells = nx.saturating_mul(ny);
            if cells <= MAX_CELLS {
                break (gx0, gx1, gy0, gy1);
            }
            let factor = ((cells as f64 / MAX_CELLS as f64).sqrt().ceil()).max(2.0) as f32;
            cell *= factor;
        };
        let nx = (gx1 as i64 - gx0 as i64 + 1) as usize;
        let ny = (gy1 as i64 - gy0 as i64 + 1) as usize;
        let cells = nx * ny;
        let last = pts.len() - 1;
        let segs_n = pts
            .len()
            .saturating_sub(1)
            .max(usize::from(!pts.is_empty()));
        let mut offsets = vec![0u32; cells + 1];
        let seg_cells = |k: usize| {
            let (a, b) = (pts[k], pts[(k + 1).min(last)]);
            let cx0 = ((a[0].min(b[0]) - reach) / cell).floor() as i32;
            let cx1 = ((a[0].max(b[0]) + reach) / cell).floor() as i32;
            let cy0 = ((a[1].min(b[1]) - reach) / cell).floor() as i32;
            let cy1 = ((a[1].max(b[1]) + reach) / cell).floor() as i32;
            (cx0, cx1, cy0, cy1)
        };
        for k in 0..segs_n {
            let (cx0, cx1, cy0, cy1) = seg_cells(k);
            for cy in cy0..=cy1 {
                let iy = (cy - gy0) as usize;
                for cx in cx0..=cx1 {
                    let ix = (cx - gx0) as usize;
                    offsets[iy * nx + ix + 1] += 1;
                }
            }
        }
        for i in 1..=cells {
            offsets[i] += offsets[i - 1];
        }
        let mut cursor = offsets[..cells].to_vec();
        let mut segs = vec![0u32; offsets[cells] as usize];
        for k in 0..segs_n {
            let (cx0, cx1, cy0, cy1) = seg_cells(k);
            for cy in cy0..=cy1 {
                let iy = (cy - gy0) as usize;
                for cx in cx0..=cx1 {
                    let ix = (cx - gx0) as usize;
                    let c = iy * nx + ix;
                    let pos = cursor[c] as usize;
                    segs[pos] = k as u32;
                    cursor[c] += 1;
                }
            }
        }
        Self {
            pts,
            cell,
            gx0,
            gy0,
            nx,
            ny,
            offsets,
            segs,
        }
    }

    pub fn dist(&self, p: [f32; 2]) -> f32 {
        if self.pts.is_empty() || self.nx == 0 {
            return f32::INFINITY;
        }
        let cx = (p[0] / self.cell).floor() as i32 - self.gx0;
        let cy = (p[1] / self.cell).floor() as i32 - self.gy0;
        if cx < 0 || cy < 0 || cx as usize >= self.nx || cy as usize >= self.ny {
            return f32::INFINITY;
        }
        let cell = cy as usize * self.nx + cx as usize;
        let start = self.offsets[cell] as usize;
        let end = self.offsets[cell + 1] as usize;
        let segs = &self.segs[start..end];
        let last = self.pts.len() - 1;
        segs.iter()
            .map(|&k| {
                let k = k as usize;
                seg_dist(p, self.pts[k], self.pts[(k + 1).min(last)])
            })
            .fold(f32::INFINITY, f32::min)
    }
}

/// Points along the polyline `pts`, `step` apart, its ends included.
pub fn resample(pts: &[[f32; 2]], step: f32) -> Vec<[f32; 2]> {
    let Some(&first) = pts.first() else {
        return Vec::new();
    };
    let step = step.max(1e-3);
    let mut out = vec![first];
    let mut left = step;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut t = left;
        while t <= len {
            let f = t / len;
            out.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
            t += step;
        }
        left = t - len;
    }
    let last = pts[pts.len() - 1];
    if out.last() != Some(&last) {
        out.push(last);
    }
    out
}

/// At most `max` of `v`, evenly picked.
pub(super) fn thin<T: Copy>(v: &[T], max: usize) -> Vec<T> {
    if v.len() <= max {
        return v.to_vec();
    }
    (0..max).map(|k| v[k * v.len() / max]).collect()
}

/// A painted stroke: seamless cloning on the stroke's shape, every pixel within the
/// radius of its centre line. The rim's differences are spread inside by inverse
/// square distance over rim points evenly spaced along the outline, which on a disc
/// is the Poisson integral of [`super::heal_spot`]; the rim points lie on brush circles
/// spaced a third of the radius apart, where they reach out of the stroke.
pub(super) fn heal_stroke(out: &mut [[f32; 3]], w: usize, h: usize, spot: &HealSpot) {
    let r = (spot.radius * w.max(h) as f32).max(MIN_RADIUS);
    let ox = ((spot.from[0] - spot.at[0]) * w as f32).round() as isize;
    let oy = ((spot.from[1] - spot.at[1]) * h as f32).round() as isize;
    let opacity = (spot.opacity / 100.0).clamp(0.0, 1.0);
    if (ox == 0 && oy == 0) || opacity <= 0.0 {
        return;
    }
    let pts: Vec<[f32; 2]> = spot
        .points()
        .iter()
        .map(|p| [p[0] * w as f32 - 0.5, p[1] * h as f32 - 0.5])
        .collect();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if hi[0] + r < 0.0 || hi[1] + r < 0.0 || lo[0] - r > w as f32 || lo[1] - r > h as f32 {
        return;
    }
    let x0 = ((lo[0] - r).floor().max(0.0)) as usize;
    let x1 = (((hi[0] + r).ceil() as isize).clamp(0, w as isize - 1)) as usize;
    let y0 = ((lo[1] - r).floor().max(0.0)) as usize;
    let y1 = (((hi[1] + r).ceil() as isize).clamp(0, h as isize - 1)) as usize;
    if x0 > x1 || y0 > y1 {
        return;
    }
    let matched = spot.mode == HealMode::Heal;
    let (fx, fy) = (ox as f32, oy as f32);
    let n = ((r * PI / 2.0) as usize).clamp(24, 96);
    let centres = if matched {
        resample(&pts, (r / 3.0).max(0.5))
    } else {
        Vec::new()
    };
    let line = Polyline::new(pts, r + 2.0);
    let rim = if matched {
        let mut rim_pts: Vec<([f32; 2], [f32; 3])> = Vec::new();
        let frame: &[[f32; 3]] = out;
        for c in &centres {
            for k in 0..n {
                let a = TAU * k as f32 / n as f32;
                let u = [a.cos(), a.sin()];
                let q = [c[0] + u[0] * r, c[1] + u[1] * r];
                if line.dist(q) < r - 0.25 {
                    continue;
                }
                let mut d = [0.0f32; 3];
                for rr in [r + 0.5, r + 1.5] {
                    let (x, y) = (c[0] + u[0] * rr, c[1] + u[1] * rr);
                    let dst = log_bilinear(frame, w, h, x, y);
                    let src = log_bilinear(frame, w, h, x + fx, y + fy);
                    for i in 0..3 {
                        d[i] += (dst[i] - src[i]) / 2.0;
                    }
                }
                rim_pts.push((q, d));
            }
        }
        let rim_pts = thin(&rim_pts, 768);
        Rim::from_points(&rim_pts)
    } else {
        Rim::from_points(&[])
    };
    let rim_view = rim.view();
    let base = out.as_mut_ptr() as usize;
    // The source reads and healed pixels are disjoint when their boxes do,
    // so each row can be written in place without a patch copy.
    let sx0 = (x0 as isize + ox).clamp(0, w as isize - 1) as usize;
    let sx1 = (x1 as isize + ox).clamp(0, w as isize - 1) as usize;
    let sy0 = (y0 as isize + oy).clamp(0, h as isize - 1) as usize;
    let sy1 = (y1 as isize + oy).clamp(0, h as isize - 1) as usize;
    let disjoint = sx1 < x0 || sx0 > x1 || sy1 < y0 || sy0 > y1;
    let heal_px = |x: usize, y: usize| -> Option<(usize, [f32; 3])> {
        let p = [x as f32, y as f32];
        let d = line.dist(p);
        if d >= r {
            return None;
        }
        let t = ((1.0 - d / r) / (1.0 - FEATHER)).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t) * opacity;
        let (diff, sum) = if matched {
            rim::accumulate(&rim_view, p[0], p[1], 1.0, 1e-3)
        } else {
            ([0.0f32; 3], 1.0)
        };
        let frame = base as *const [f32; 3];
        let dst = log_px(unsafe { *frame.add(y * w + x) });
        let src = log_at_ptr(frame, w, h, x as isize + ox, y as isize + oy);
        let v = [0, 1, 2].map(|c| {
            (dst[c] * (1.0 - weight) + (src[c] + diff[c] / sum.max(1e-12)) * weight).exp()
        });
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

//! Dodge & burn: print time changed by hand over parts of the frame, as a printer
//! holds back a shadow with a card or burns in a sky through a hole in one.
//!
//! Strokes are brush paths in the source image (see [`BurnStroke`]); this turns them
//! into a map of stops per output pixel, which the renderer adds to the print time
//! before the tone profile (`CurveLut::apply_rgb_shifted`), exactly as the global
//! print exposure moves it. It comes after the analysis and never changes it.

use rayon::prelude::*;

use super::decode::GeometryMap;
use super::settings::BurnStroke;

/// Dab spacing along a stroke, as a share of its radius.
const SPACING: f32 = 0.25;

/// Dab centres in output pixels, evenly spaced along the stroke's path.
fn dabs(stroke: &BurnStroke, map: &GeometryMap, w: f32, h: f32, radius: f32) -> Vec<(f32, f32)> {
    let pts: Vec<(f32, f32)> = stroke
        .points
        .iter()
        .map(|p| map.to_view(p[0] * w - 0.5, p[1] * h - 0.5))
        .collect();
    let step = (radius * SPACING).max(0.5);
    let mut out = Vec::new();
    let Some(&first) = pts.first() else {
        return out;
    };
    out.push(first);
    // Distance walked since the last dab.
    let mut carry = 0.0;
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut t = step - carry;
        while t <= len {
            let f = t / len;
            out.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
            t += step;
        }
        carry = (carry + len) % step;
    }
    out
}

/// One dab's coverage stamp over its horizontal span of one output row.
struct Stamp {
    cx: f32,
    dy: f32,
    r2: f32,
    inner2: f32,
    radius: f32,
    inv_fade: f32,
    flow: f32,
    bx0: usize,
}

impl Stamp {
    fn apply(&self, cover: &mut [f32], xa: usize, xb: usize) {
        #[cfg(target_arch = "aarch64")]
        self.apply_neon(cover, xa, xb);
        #[cfg(not(target_arch = "aarch64"))]
        self.apply_scalar(cover, xa, xb);
    }

    fn apply_scalar(&self, cover: &mut [f32], xa: usize, xb: usize) {
        let dy = self.dy;
        for x in xa..xb {
            let dx = x as f32 - self.cx;
            let d2 = dx * dx + dy * dy;
            if d2 >= self.r2 {
                continue;
            }
            let f = if d2 <= self.inner2 {
                self.flow
            } else {
                let t = (self.radius - d2.sqrt()) * self.inv_fade;
                self.flow * (t * t * (3.0 - 2.0 * t))
            };
            let m = &mut cover[x - self.bx0];
            *m += (1.0 - *m) * f;
        }
    }

    #[cfg(target_arch = "aarch64")]
    fn apply_neon(&self, cover: &mut [f32], xa: usize, xb: usize) {
        use std::arch::aarch64::*;
        let mut x = xa;
        // SAFETY: the vector loop only reads/writes `cover[x - bx0]` for
        // x..x+4 inside xa..xb, which the caller clamps to the cover buffer;
        // the tail runs the scalar path. Per-dab order and arithmetic match.
        unsafe {
            let offsets = [0.0f32, 1.0, 2.0, 3.0];
            let mut xv = vaddq_f32(vdupq_n_f32(xa as f32), vld1q_f32(offsets.as_ptr()));
            let four = vdupq_n_f32(4.0);
            let cx = vdupq_n_f32(self.cx);
            let dy2 = vdupq_n_f32(self.dy * self.dy);
            let r2 = vdupq_n_f32(self.r2);
            let inner2 = vdupq_n_f32(self.inner2);
            let radius = vdupq_n_f32(self.radius);
            let inv = vdupq_n_f32(self.inv_fade);
            let flow = vdupq_n_f32(self.flow);
            let one = vdupq_n_f32(1.0);
            let two = vdupq_n_f32(2.0);
            let three = vdupq_n_f32(3.0);
            while x + 4 <= xb {
                let dx = vsubq_f32(xv, cx);
                let d2 = vaddq_f32(vmulq_f32(dx, dx), dy2);
                let valid = vcgtq_f32(r2, d2);
                let inner = vcleq_f32(d2, inner2);
                let t = vmulq_f32(vsubq_f32(radius, vsqrtq_f32(d2)), inv);
                let smooth = vmulq_f32(vmulq_f32(t, t), vsubq_f32(three, vmulq_f32(two, t)));
                let f = vbslq_f32(inner, flow, vmulq_f32(flow, smooth));
                let base = x - self.bx0;
                let m = vld1q_f32(cover.as_ptr().add(base));
                let next = vaddq_f32(m, vmulq_f32(vsubq_f32(one, m), f));
                vst1q_f32(cover.as_mut_ptr().add(base), vbslq_f32(valid, next, m));
                x += 4;
                xv = vaddq_f32(xv, four);
            }
        }
        if x < xb {
            self.apply_scalar(cover, x, xb);
        }
    }
}

/// Print time in stops per pixel of the output `map` describes, for `strokes` drawn
/// on a `src_w` × `src_h` source. `None` without strokes.
pub fn exposure_map(
    strokes: &[BurnStroke],
    map: &GeometryMap,
    src_w: usize,
    src_h: usize,
) -> Option<Vec<f32>> {
    if strokes.is_empty() || src_w == 0 || src_h == 0 {
        return None;
    }
    let (ow, oh) = map.out;
    let long = src_w.max(src_h) as f32;
    let mut local = vec![0.0f32; ow * oh];
    for stroke in strokes {
        let radius = (stroke.radius * long).max(0.5);
        let inner = radius * (1.0 - stroke.feather.clamp(0.0, 100.0) / 100.0);
        let flow = (stroke.flow / 100.0).clamp(0.01, 1.0);
        let centres = dabs(stroke, map, src_w as f32, src_h as f32, radius);
        if centres.is_empty() {
            continue;
        }
        // The stroke's bounding box on the output.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in &centres {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let bx0 = (x0 - radius).floor().max(0.0) as usize;
        let by0 = (y0 - radius).floor().max(0.0) as usize;
        let bx1 = ((x1 + radius).ceil().max(0.0) as usize).min(ow);
        let by1 = ((y1 + radius).ceil().max(0.0) as usize).min(oh);
        if bx0 >= bx1 || by0 >= by1 {
            continue;
        }
        let (ev, erase) = (stroke.ev, stroke.erase);
        let (r2, inner2) = (radius * radius, inner * inner);
        let inv_fade = 1.0 / (radius - inner).max(1e-6);
        // Bin each dab into the rows it can touch (with a one-row guard on
        // either side and the exact vertical test kept per row), so each row
        // no longer scans every dab of the stroke. Filling in dab order keeps
        // the per-row centre order, and so the float accumulation order, as is.
        let rows_n = by1 - by0;
        let row_span = |cy: f32| -> (usize, usize) {
            let lo = ((cy - radius).floor() as isize)
                .saturating_sub(2)
                .clamp(by0 as isize, by1 as isize) as usize;
            let hi = ((cy + radius).ceil() as isize)
                .saturating_add(2)
                .clamp(by0 as isize, by1 as isize) as usize;
            (lo, hi)
        };
        let mut diff = vec![0i32; rows_n + 1];
        for &(_, cy) in &centres {
            let (lo, hi) = row_span(cy);
            if lo < hi {
                diff[lo - by0] += 1;
                diff[hi - by0] -= 1;
            }
        }
        let mut starts = Vec::with_capacity(rows_n + 1);
        let (mut active, mut total) = (0i32, 0usize);
        for &d in &diff[..rows_n] {
            starts.push(total);
            active += d;
            total += active as usize;
        }
        starts.push(total);
        let mut entries = vec![0u32; total];
        let mut cursor = starts[..rows_n].to_vec();
        for (ci, &(_, cy)) in centres.iter().enumerate() {
            let (lo, hi) = row_span(cy);
            for y in lo..hi {
                let slot = y - by0;
                entries[cursor[slot]] = ci as u32;
                cursor[slot] += 1;
            }
        }
        local
            .par_chunks_mut(ow)
            .enumerate()
            .skip(by0)
            .take(rows_n)
            .for_each_init(
                || vec![0.0f32; bx1 - bx0],
                |cover, (y, row)| {
                    let ri = y - by0;
                    let bin = &entries[starts[ri]..starts[ri + 1]];
                    if bin.is_empty() {
                        return;
                    }
                    let fy = y as f32;
                    cover.fill(0.0);
                    let mut any = false;
                    for &ci in bin {
                        let (cx, cy) = centres[ci as usize];
                        let dy = cy - fy;
                        if dy.abs() >= radius {
                            continue;
                        }
                        any = true;
                        let half = (r2 - dy * dy).max(0.0).sqrt();
                        let xa = ((cx - half).floor().max(bx0 as f32) as usize).max(bx0);
                        let xb = ((cx + half).ceil().max(0.0) as usize + 1).min(bx1);
                        Stamp {
                            cx,
                            dy,
                            r2,
                            inner2,
                            radius,
                            inv_fade,
                            flow,
                            bx0,
                        }
                        .apply(cover, xa, xb);
                    }
                    if !any {
                        return;
                    }
                    if erase {
                        for (v, m) in row[bx0..bx1].iter_mut().zip(cover.iter()) {
                            *v *= 1.0 - *m;
                        }
                    } else {
                        for (v, m) in row[bx0..bx1].iter_mut().zip(cover.iter()) {
                            *v += ev * *m;
                        }
                    }
                },
            );
    }
    Some(local)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dab(at: [f32; 2], ev: f32) -> BurnStroke {
        BurnStroke {
            points: vec![at],
            radius: 0.05,
            feather: 0.0,
            flow: 100.0,
            ev,
            erase: false,
        }
    }

    #[test]
    fn no_strokes_no_map() {
        let map = GeometryMap::new(100, 60, 0, false, 0.0, [0.0; 4]);
        assert!(exposure_map(&[], &map, 100, 60).is_none());
    }

    #[test]
    fn a_dab_lands_where_the_geometry_puts_its_source_point() {
        let (w, h) = (120usize, 80usize);
        for rotation in 0..4u8 {
            for flip in [false, true] {
                for angle in [0.0f32, 4.0] {
                    for insets in [[0.0; 4], [10.0, 5.0, 15.0, 10.0]] {
                        let map = GeometryMap::new(w, h, rotation, flip, angle, insets);
                        let at = [0.45, 0.55];
                        let m = exposure_map(&[dab(at, 1.0)], &map, w, h).unwrap();
                        let (ow, _) = map.out;
                        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
                        for (i, v) in m.iter().enumerate() {
                            sx += (i % ow) as f32 * v;
                            sy += (i / ow) as f32 * v;
                            n += v;
                        }
                        let (vx, vy) = map.to_view(at[0] * w as f32 - 0.5, at[1] * h as f32 - 0.5);
                        assert!(
                            (sx / n - vx).abs() < 0.5 && (sy / n - vy).abs() < 0.5,
                            "rot {rotation} flip {flip} angle {angle}"
                        );
                        let peak = m.iter().cloned().fold(0.0, f32::max);
                        assert!((peak - 1.0).abs() < 1e-5, "full flow, no feather: one stop");
                    }
                }
            }
        }
    }

    #[test]
    fn strokes_add_and_erase_takes_away() {
        let map = GeometryMap::new(100, 100, 0, false, 0.0, [0.0; 4]);
        let at = |m: &[f32]| m[50 * 100 + 50];
        let dodge = dab([0.5, 0.5], 0.5);
        let burn = dab([0.5, 0.5], -0.25);
        let m = exposure_map(&[dodge.clone(), burn], &map, 100, 100).unwrap();
        assert!((at(&m) - 0.25).abs() < 1e-5);
        assert_eq!(m[5 * 100 + 5], 0.0, "nothing outside the brush");
        let erase = BurnStroke {
            erase: true,
            ..dab([0.5, 0.5], 0.0)
        };
        let m = exposure_map(&[dodge, erase], &map, 100, 100).unwrap();
        assert!(at(&m).abs() < 1e-5);
    }

    #[test]
    fn feather_and_flow_soften() {
        let map = GeometryMap::new(200, 200, 0, false, 0.0, [0.0; 4]);
        let soft = BurnStroke {
            feather: 100.0,
            ..dab([0.5, 0.5], 1.0)
        };
        let m = exposure_map(&[soft], &map, 200, 200).unwrap();
        // Coverage falls from the centre to the rim.
        let row: Vec<f32> = (100..112).map(|x| m[100 * 200 + x]).collect();
        assert!(row.windows(2).all(|p| p[1] <= p[0] + 1e-6), "{row:?}");
        assert!(row[0] > 0.9 && row[9] < 0.2);
        let light = BurnStroke {
            flow: 25.0,
            ..dab([0.5, 0.5], 1.0)
        };
        let m = exposure_map(&[light], &map, 200, 200).unwrap();
        assert!(
            (m[100 * 200 + 100] - 0.25).abs() < 1e-5,
            "one dab at a quarter flow"
        );
        // A line of dabs builds up beyond one dab's flow.
        let line = BurnStroke {
            points: vec![[0.3, 0.5], [0.7, 0.5]],
            flow: 25.0,
            ..dab([0.5, 0.5], 1.0)
        };
        let m = exposure_map(&[line], &map, 200, 200).unwrap();
        assert!(m[100 * 200 + 100] > 0.5);
    }
}

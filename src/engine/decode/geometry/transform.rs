use std::borrow::Cow;

/// Output dimensions of an area-averaging downscale to `max`, or `None` when
/// the image already fits (`max == 0` is handled through the long edge).
pub(crate) fn downscale_size(w: usize, h: usize, max: usize) -> Option<(usize, usize)> {
    let long = w.max(h);
    if long <= max || w == 0 || h == 0 {
        return None;
    }
    let scale = max as f64 / long as f64;
    Some((
        ((w as f64 * scale).round() as usize).max(1),
        ((h as f64 * scale).round() as usize).max(1),
    ))
}

/// Source bounds `[start, end)` of every destination cell along one axis.
pub(crate) fn downscale_bounds(src: usize, dst: usize) -> Vec<(usize, usize)> {
    (0..dst)
        .map(|i| {
            let a = i * src / dst;
            (a, ((i + 1) * src / dst).max(a + 1).min(src))
        })
        .collect()
}

/// Area-averaging downscale so the long edge is at most `max`.
pub fn downscale(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    max: usize,
) -> (Vec<[f32; 3]>, usize, usize) {
    let Some((nw, nh)) = downscale_size(w, h, max) else {
        return (data.to_vec(), w, h);
    };
    // Bounds depend only on one coordinate, so work them out once.
    let xb = downscale_bounds(w, nw);
    let yb = downscale_bounds(h, nh);
    let mut out = vec![[0.0f32; 3]; nw * nh];
    use rayon::prelude::*;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let (y0, y1) = yb[y];
        for (x, p) in row.iter_mut().enumerate() {
            let (x0, x1) = xb[x];
            let mut s = [0.0f32; 3];
            for line in data[y0 * w..y1 * w].chunks_exact(w) {
                for q in &line[x0..x1] {
                    s[0] += q[0];
                    s[1] += q[1];
                    s[2] += q[2];
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            *p = [s[0] / n, s[1] / n, s[2] / n];
        }
    });
    (out, nw, nh)
}

#[cfg(test)]
fn crop_rect(w: usize, h: usize, insets: [f32; 4]) -> Option<(usize, usize, usize, usize)> {
    if insets.iter().all(|v| *v <= 0.0) {
        return None;
    }
    let l = ((insets[0].clamp(0.0, 45.0) / 100.0) * w as f32) as usize;
    let t = ((insets[1].clamp(0.0, 45.0) / 100.0) * h as f32) as usize;
    let r = ((insets[2].clamp(0.0, 45.0) / 100.0) * w as f32) as usize;
    let b = ((insets[3].clamp(0.0, 45.0) / 100.0) * h as f32) as usize;
    let nw = w.saturating_sub(l + r).max(1);
    let nh = h.saturating_sub(t + b).max(1);
    // The rounded insets can vanish on a small frame; keep the input then.
    if l == 0 && t == 0 && nw == w && nh == h {
        return None;
    }
    Some((l, t, nw, nh))
}

#[cfg(test)]
fn crop_cow<'a>(
    data: Cow<'a, [[f32; 3]]>,
    w: usize,
    h: usize,
    insets: [f32; 4],
) -> (Cow<'a, [[f32; 3]]>, usize, usize) {
    let Some((l, t, nw, nh)) = crop_rect(w, h, insets) else {
        return (data, w, h);
    };
    let mut out = vec![[0.0f32; 3]; nw * nh];
    let src = &data[..];
    use rayon::prelude::*;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let start = (t + y) * w + l;
        row.copy_from_slice(&src[start..start + nw]);
    });
    (Cow::Owned(out), nw, nh)
}

/// Crop by insets in percent [left, top, right, bottom].
#[cfg(test)]
pub fn crop(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    insets: [f32; 4],
) -> (Vec<[f32; 3]>, usize, usize) {
    let (d, nw, nh) = crop_cow(Cow::Borrowed(data), w, h, insets);
    (d.into_owned(), nw, nh)
}

/// Size of the rectangle [`straighten`] keeps, for the angle's cosine and sine.
pub(super) fn straightened_size(wf: f32, hf: f32, c: f32, s: f32) -> (usize, usize) {
    let sc = (hf / (hf * c.abs() + wf * s.abs())).min(wf / (wf * c.abs() + hf * s.abs()));
    (((wf * sc) as usize).max(1), ((hf * sc) as usize).max(1))
}

fn straighten_cow<'a>(
    data: Cow<'a, [[f32; 3]]>,
    w: usize,
    h: usize,
    deg: f32,
) -> (Cow<'a, [[f32; 3]]>, usize, usize) {
    if deg.abs() < 0.01 || w < 2 || h < 2 {
        return (data, w, h);
    }
    let data = &data[..];
    let th = deg.to_radians();
    let (c, s) = (th.cos(), th.sin());
    let (wf, hf) = (w as f32, h as f32);
    let (nw, nh) = straightened_size(wf, hf, c, s);
    let (cx, cy) = ((wf - 1.0) / 2.0, (hf - 1.0) / 2.0);
    let (ox, oy) = ((nw as f32 - 1.0) / 2.0, (nh as f32 - 1.0) / 2.0);
    let mut out = vec![[0.0f32; 3]; nw * nh];
    use rayon::prelude::*;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        // `dx = x - ox`, so the per-row part of the source coordinates is
        // fixed and the loop only adds `x * c` / `-x * s`.
        let dy = y as f32 - oy;
        let sx0 = cx - ox * c + dy * s;
        let sy0 = cy + ox * s + dy * c;
        for (x, p) in row.iter_mut().enumerate() {
            let xf = x as f32;
            let sx = (sx0 + xf * c).clamp(0.0, wf - 1.001);
            let sy = (sy0 - xf * s).clamp(0.0, hf - 1.001);
            let (x0, y0) = (sx as usize, sy as usize);
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            let r0 = &data[y0 * w..y0 * w + w];
            let r1 = &data[(y0 + 1) * w..(y0 + 1) * w + w];
            let (a, b, cc, d) = (r0[x0], r0[x0 + 1], r1[x0], r1[x0 + 1]);
            let (rx, ry) = (1.0 - fx, 1.0 - fy);
            let (w00, w10, w01, w11) = (rx * ry, fx * ry, rx * fy, fx * fy);
            *p = [
                a[0] * w00 + b[0] * w10 + cc[0] * w01 + d[0] * w11,
                a[1] * w00 + b[1] * w10 + cc[1] * w01 + d[1] * w11,
                a[2] * w00 + b[2] * w10 + cc[2] * w01 + d[2] * w11,
            ];
        }
    });
    (Cow::Owned(out), nw, nh)
}

/// Fine rotation (degrees, clockwise) with bilinear sampling, cropped to the
/// largest rectangle of the original aspect ratio that contains no border.
pub fn straighten(
    data: &[[f32; 3]],
    w: usize,
    h: usize,
    deg: f32,
) -> (Vec<[f32; 3]>, usize, usize) {
    let (d, nw, nh) = straighten_cow(Cow::Borrowed(data), w, h, deg);
    (d.into_owned(), nw, nh)
}

use super::super::{ANALYSIS_SIZE, Negative};
use crate::engine::decode;
use crate::engine::look;
use crate::engine::settings::{ImageType, Settings};

/// Percent of each side the analysis leaves out after [`frame_insets`]
/// (the plugin's `filmBorder` default, once a setting). Below 5 % the chart
/// tests' shaded scenes and flat-field falloff lose their neutrality.
const ANALYSIS_MARGIN: f32 = 5.0;

/// The 600px, border-cropped, blurred analysis buffer. Film rebate, holder
/// and light past the film are trimmed off the edges first (see
/// [`frame_insets`]), then [`ANALYSIS_MARGIN`].
pub fn analysis_buffer(neg: &Negative, s: &Settings) -> Negative {
    // `decode::downscale` returns a copy when the frame is already small
    // enough; crop and blur straight from the frame instead of copying first.
    if neg.width == 0 || neg.height == 0 || neg.width.max(neg.height) <= ANALYSIS_SIZE {
        return analysis_buffer_of(&neg.data, neg.width, neg.height, s);
    }
    let (d, w, h) = decode::downscale(&neg.data, neg.width, neg.height, ANALYSIS_SIZE);
    analysis_buffer_of(&d, w, h, s)
}

/// Crop and blur an already downscaled (or small enough) frame.
fn analysis_buffer_of(data: &[[f32; 3]], w: usize, h: usize, s: &Settings) -> Negative {
    let first = if s.image_type == ImageType::EditOnly {
        [0.0; 4]
    } else {
        frame_insets(data, w, h)
    };
    // The rebate trim and the margin are two crops of the same buffer; their
    // rounding composes into one rect, so the buffer is copied once.
    let (x0, y0, nw, nh) = combined_rect(crop_rect(w, h, first), [ANALYSIS_MARGIN; 4]);
    let cropped;
    let src: &[[f32; 3]] = if (x0, y0, nw, nh) == (0, 0, w, h) {
        data
    } else {
        cropped = crop_region(data, w, x0, y0, nw, nh);
        &cropped
    };
    let d = look::gaussian_blur_3(src, nw, nh, 2.0);
    Negative::new(nw, nh, d)
}

/// The pixel rect (left, top, width, height) that `decode::crop` keeps for
/// insets in percent [left, top, right, bottom], or the whole buffer. Mirrors
/// the rounding of `decode::crop` so two crops can be composed into one.
fn crop_rect(w: usize, h: usize, insets: [f32; 4]) -> (usize, usize, usize, usize) {
    if w == 0 || h == 0 || insets.iter().all(|v| *v <= 0.0) {
        return (0, 0, w, h);
    }
    let l = ((insets[0].clamp(0.0, 45.0) / 100.0) * w as f32) as usize;
    let t = ((insets[1].clamp(0.0, 45.0) / 100.0) * h as f32) as usize;
    let r = ((insets[2].clamp(0.0, 45.0) / 100.0) * w as f32) as usize;
    let b = ((insets[3].clamp(0.0, 45.0) / 100.0) * h as f32) as usize;
    let nw = w.saturating_sub(l + r).max(1);
    let nh = h.saturating_sub(t + b).max(1);
    if l == 0 && t == 0 && nw == w && nh == h {
        return (0, 0, w, h);
    }
    (l, t, nw, nh)
}

/// `rect` (already in `w`×`h` pixels) cropped to `insets`, as one rect.
fn combined_rect(
    rect: (usize, usize, usize, usize),
    insets: [f32; 4],
) -> (usize, usize, usize, usize) {
    let (x0, y0, cw, ch) = rect;
    let (x, y, nw, nh) = crop_rect(cw, ch, insets);
    (x0 + x, y0 + y, nw, nh)
}

/// Copy the `nw`×`nh` rect at (`x0`, `y0`) out of a `w`-wide buffer.
fn crop_region(
    d: &[[f32; 3]],
    w: usize,
    x0: usize,
    y0: usize,
    nw: usize,
    nh: usize,
) -> Vec<[f32; 3]> {
    if w == 0 || nw == 0 || nh == 0 {
        return Vec::new();
    }
    use rayon::prelude::*;
    let mut out = vec![[0.0f32; 3]; nw * nh];
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let start = (y0 + y) * w + x0;
        row.copy_from_slice(&d[start..start + nw]);
    });
    out
}

/// Whether a density is not image: unexposed film (within 0.05 D of the
/// base), light past the film (thinner than the base), or the holder (at
/// least `opaque` in every channel).
fn not_image(p: [f32; 3], opaque: f32) -> bool {
    p.iter().all(|d| d.abs() < 0.05)
        || p.iter().any(|&d| d < -0.15)
        || p.iter().all(|&d| d > opaque)
}

/// Density from which an edge counts as holder: within 0.2 D of the
/// frame's densest area. A holder or mask reads as dense as the scan can
/// measure, which for many scanners and cameras is only 2–2.5 D.
pub(super) fn opaque_density(d: &[[f32; 3]]) -> f32 {
    let v: Vec<f32> = d.iter().map(|p| p[0].min(p[1]).min(p[2])).collect();
    opaque_from_minima(v)
}

/// [`opaque_density`] from per-pixel minima already collected in a scan.
pub(super) fn opaque_from_minima(mut v: Vec<f32>) -> f32 {
    (quantile(&mut v, 0.999) as f32 - 0.2).max(1.4)
}

/// Insets (percent: left, top, right, bottom) that trim the rows and columns
/// along the edges that are mostly not image, up to 20 % per side, plus two
/// lines for the soft edge between film border and image.
fn frame_insets(d: &[[f32; 3]], w: usize, h: usize) -> [f32; 4] {
    let opaque = opaque_density(d);
    let line_is_border = |pixels: &mut dyn Iterator<Item = [f32; 3]>| {
        let (mut n, mut border) = (0usize, 0usize);
        for p in pixels {
            n += 1;
            border += not_image(p, opaque) as usize;
        }
        n > 0 && border * 2 >= n
    };
    let (mx, my) = (w / 10, h / 10);
    let row = |y: usize| line_is_border(&mut (mx..w - mx).map(|x| d[y * w + x]));
    let col = |x: usize| line_is_border(&mut (my..h - my).map(|y| d[y * w + x]));
    let run = |n: usize, f: &dyn Fn(usize) -> bool| match (0..n / 5).take_while(|&i| f(i)).count() {
        0 => 0,
        k => k + 2,
    };
    let left = run(w, &|i| col(i));
    let right = run(w, &|i| col(w - 1 - i));
    let top = run(h, &|i| row(i));
    let bottom = run(h, &|i| row(h - 1 - i));
    let pct = |v: usize, n: usize| v as f32 * 100.0 / n as f32;
    [pct(left, w), pct(top, h), pct(right, w), pct(bottom, h)]
}

/// Index into the sorted order that [`quantile`]`(q)` reports for `n` values.
pub(super) fn quantile_index(n: usize, q: f64) -> usize {
    (n.saturating_sub(1) as f64 * q.clamp(0.0, 1.0)).round() as usize
}

/// Value at quantile `q` (0..1) of `v` (reordered in place).
pub(super) fn quantile(v: &mut [f32], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let i = quantile_index(v.len(), q);
    let (_, x, _) = v.select_nth_unstable_by(i, |a, b| a.total_cmp(b));
    *x as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Composing the two crops' rounding into one rect copies exactly the
    /// pixels two `decode::crop` passes would leave.
    #[test]
    fn one_crop_pass_matches_two() {
        let (w, h) = (97usize, 61usize);
        let d: Vec<[f32; 3]> = (0..w * h)
            .map(|i| [i as f32, (i % 7) as f32, 1.0])
            .collect();
        for first in [
            [0.0; 4],
            [2.5, 0.0, 0.0, 1.5],
            [10.0, 5.0, 15.0, 10.0],
            [40.0, 40.0, 40.0, 40.0],
            [0.1, 0.1, 0.1, 0.1],
        ] {
            let (one, w1, h1) = decode::crop(&d, w, h, first);
            let (two, w2, h2) = decode::crop(&one, w1, h1, [ANALYSIS_MARGIN; 4]);
            let (x0, y0, nw, nh) = combined_rect(crop_rect(w, h, first), [ANALYSIS_MARGIN; 4]);
            assert_eq!((nw, nh), (w2, h2), "insets {first:?}");
            assert_eq!(crop_region(&d, w, x0, y0, nw, nh), two, "insets {first:?}");
        }
    }

    /// Degenerate sizes crop nothing rather than reading out of bounds.
    #[test]
    fn empty_buffers_crop_to_nothing() {
        assert_eq!(crop_rect(0, 0, [ANALYSIS_MARGIN; 4]), (0, 0, 0, 0));
        assert!(crop_region(&[], 0, 0, 0, 1, 1).is_empty());
    }
}

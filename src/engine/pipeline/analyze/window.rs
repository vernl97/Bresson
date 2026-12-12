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
    let (d, w, h) = decode::downscale(&neg.data, neg.width, neg.height, ANALYSIS_SIZE);
    let (d, w, h) = if s.image_type == ImageType::EditOnly {
        (d, w, h)
    } else {
        decode::crop(&d, w, h, frame_insets(&d, w, h))
    };
    let (d, w, h) = decode::crop(&d, w, h, [ANALYSIS_MARGIN; 4]);
    let d = look::gaussian_blur_3(&d, w, h, 2.0);
    Negative::new(w, h, d)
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
    let mut v: Vec<f32> = d.iter().map(|p| p[0].min(p[1]).min(p[2])).collect();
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

/// Value at quantile `q` (0..1) of `v` (reordered in place).
pub(super) fn quantile(v: &mut [f32], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    let (_, x, _) = v.select_nth_unstable_by(i, |a, b| a.total_cmp(b));
    *x as f64
}

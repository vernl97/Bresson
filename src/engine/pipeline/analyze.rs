use serde::{Deserialize, Serialize};

use super::roll::median;
use super::{ANALYSIS_SIZE, Analysis, AutoWb, Negative};
use crate::engine::curve::{self, ChannelLevels, Levels};
use crate::engine::decode;
use crate::engine::look;
use crate::engine::presets;
use crate::engine::settings::{ImageType, Settings, WbMode};
use crate::engine::skin::{self, SkinTone};

// ---- analysis ------------------------------------------------------------------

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
fn opaque_density(d: &[[f32; 3]]) -> f32 {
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
fn quantile(v: &mut [f32], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    let (_, x, _) = v.select_nth_unstable_by(i, |a, b| a.total_cmp(b));
    *x as f64
}

/// Density range of each channel: exact quantiles at the clip thresholds
/// and the median, independently per channel.
pub(super) fn channel_quantiles(buf: &Negative, t: ImageType) -> Levels {
    let (white_t, black_t) = presets::clip_thresholds(t);
    // On a negative nothing in the image is thinner than the film base:
    // such pixels are flare or light past the film, not shadows.
    let film = |p: &[f32; 3]| t != ImageType::Negative || p.iter().all(|&d| d > -0.03);
    std::array::from_fn(|c| {
        let mut v: Vec<f32> = buf.data.iter().filter(|p| film(p)).map(|p| p[c]).collect();
        // Negatives print thin black, positives print thin white.
        let (lo_q, hi_q) = match t {
            ImageType::Positive => (white_t, 1.0 - black_t),
            _ => (black_t, 1.0 - white_t),
        };
        let lo = quantile(&mut v, lo_q);
        let hi = quantile(&mut v, hi_q).max(lo + 0.05);
        let mid = quantile(&mut v, 0.5);
        ChannelLevels {
            lo,
            hi,
            mid,
            bow: 0.0,
        }
    })
}

/// Median position (share of the uncapped range) below which a frame is
/// mostly dark, as at night.
pub(super) const DARK_SHARE: f64 = 0.25;
/// Density range (D) between a frame's 97th percentile and its white end
/// that marks the area above the white-end cap as a lit subject.
const LIT_SPREAD: f64 = 0.1;

/// Smallest green density range a negative is printed over. Real scans
/// span 0.6–1.0 D (10th–90th percentile of 189 frames) and underexposed
/// night scenes from 0.3 D; nearly unexposed frames reach only 0.1 D.
pub(super) const MIN_RANGE: f64 = 0.3;

/// Smallest green density range skin is looked for in: a frame mostly at
/// its black end (a flash at night) has its white end capped close to the
/// black, with a flashed face far beyond it.
const SKIN_RANGE: f64 = 0.8;

/// The image's neutral axis: per channel `D_c = a + b · D_green`, plus
/// `bend_c · p(D_green)` where the film's layers cross over (their toes and
/// shoulders differ, so a grey's balance drifts from shadows to highlights).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NeutralAxis {
    pub fit: [(f64, f64); 3],
    /// Mean density of the tonal steps (a point on the line).
    pub centre: [f64; 3],
    /// Tonal steps (of 10) with enough near-neutral pixels.
    pub steps: usize,
    /// Curvature of each channel's neutral curve (density per D² of green).
    #[serde(default)]
    pub bend: [f64; 3],
    /// `[m, u, v]` of the quadratic `p(g) = (g − m)² − u·(g − m) − v`,
    /// orthogonal to the line over the tonal steps, so the bend leaves the
    /// fitted line as it is.
    #[serde(default)]
    pub basis: [f64; 3],
}

impl NeutralAxis {
    pub(super) fn p(&self, g: f64) -> f64 {
        let [m, u, v] = self.basis;
        let x = g - m;
        x * x - u * x - v
    }

    /// The grey of the axis at green density `g`.
    pub(super) fn at(&self, g: f64) -> [f64; 3] {
        std::array::from_fn(|c| self.fit[c].0 + self.fit[c].1 * g + self.bend[c] * self.p(g))
    }
}

/// Fewest tonal steps from which a frame's neutral axis may bend.
pub(super) const BEND_STEPS: usize = 6;
/// Largest departure (D) of a neutral curve from its straight line.
const MAX_BEND_D: f64 = 0.05;

/// The [`ChannelLevels::bow`] of a neutral curve with curvature `bend`
/// (density per D² of green) over green span `span_g` and channel span
/// `span_c`, bounded so the curve stays within [`MAX_BEND_D`] of the line.
pub(super) fn bow_for(bend: f64, span_g: f64, span_c: f64) -> f64 {
    let span_c = span_c.max(1e-3);
    let limit = curve::MAX_BOW.min(4.0 * MAX_BEND_D / span_c);
    (-bend * span_g * span_g / span_c).clamp(-limit, limit)
}

/// Analysed levels: green's own density range, with red and blue placed on
/// the image's neutral axis (see [`neutral_axis`]) so their slopes match the
/// film's per-layer H&D slopes. Keeps each channel's own range when the
/// image has too little near-neutral content.
pub fn levels_from_buffer(buf: &Negative, t: ImageType) -> (Levels, Option<NeutralAxis>) {
    let mut l = channel_quantiles(buf, t);
    if t == ImageType::Negative {
        // A light source or specular in the frame is far denser than the
        // scene around it and would print the whole scene dark: keep green's
        // white end within twice its shadow-to-median span above the median,
        // and shorten every channel's range by the same fraction so neutrals
        // stay neutral. A lit subject in a mostly dark frame (a flash at
        // night) is different: it spans many tones above that cap, and only
        // its top 3 % of the frame may clip (Fuji counts an extreme from 3 %
        // of the area). A light source is one plateau of density; a holder
        // or mask left in the frame is left out, as dense as the scan reads.
        let g = l[1];
        let mut cap = (g.mid + 2.0 * (g.mid - g.lo)).max(g.mid + 0.1);
        let opaque = opaque_density(&buf.data);
        let mut v: Vec<f32> = buf
            .data
            .iter()
            .filter(|p| p.iter().all(|&d| d > -0.03) && p[1] < opaque)
            .map(|p| p[1])
            .collect();
        let (top, hi) = (quantile(&mut v, 0.97), quantile(&mut v, 0.9995));
        let dark = g.mid - g.lo < DARK_SHARE * (hi - g.lo);
        if dark && top > cap && hi - top > LIT_SPREAD {
            cap = top;
        }
        let f = ((cap - g.lo) / (g.hi - g.lo).max(1e-6)).min(1.0);
        for c in l.iter_mut() {
            c.hi = c.lo + (c.hi - c.lo) * f;
        }
        // A nearly unexposed frame has almost no density above the base:
        // stretched over the paper's whole range, its fog and grain print
        // as a full-range image of noise. Printed over at least
        // `MIN_RANGE`, what little it has prints dark.
        let span = l[1].hi - l[1].lo;
        if span < MIN_RANGE {
            let f = MIN_RANGE / span.max(1e-3);
            for c in l.iter_mut() {
                c.hi = c.lo + (c.hi - c.lo) * f;
            }
        }
    }
    let own = l;
    let mut axis = None;
    for _ in 0..3 {
        let Some(fit) = neutral_axis(buf, &l, t) else {
            break;
        };
        for c in [0, 2] {
            let b = fit.fit[c].1;
            // Keep the slope within reach of the channel's own range.
            let own_b = (own[c].hi - own[c].lo) / (own[1].hi - own[1].lo).max(1e-3);
            let b = b.clamp(own_b * 0.8, own_b * 1.25);
            let at = |g: f64| fit.centre[c] + b * (g - fit.centre[1]) + fit.bend[c] * fit.p(g);
            let (lo, hi) = (at(l[1].lo), at(l[1].hi).max(at(l[1].lo) + 0.05));
            l[c] = ChannelLevels {
                lo,
                hi,
                mid: own[c].mid,
                bow: bow_for(fit.bend[c], l[1].hi - l[1].lo, hi - lo),
            };
        }
        axis = Some(fit);
    }
    (l, axis)
}

/// The neutral axis of an image: near-neutral pixels (normalised channels
/// within 0.1 of each other under the current levels `l`), binned by green
/// density into ten tonal steps, and a line `D_c = a + b · D_green` through
/// each step's grey (see [`neutral_cluster`]) for each channel. Every step weighs the same,
/// so a large area of one colour and tone can bias at most one step. With
/// [`BEND_STEPS`] steps or more the line also bends: a quadratic term fitted
/// through the steps, like the gradation-balance curves a lab scanner keeps
/// per film (Fuji US 6,160,634, EP 0 612 183). `None` without near-neutral
/// pixels in at least four steps.
fn neutral_axis(buf: &Negative, l: &Levels, t: ImageType) -> Option<NeutralAxis> {
    const BINS: usize = 10;
    // Near-neutral pixels per tonal step, with their colour offset from the
    // current axis (red and blue against green, normalised).
    let mut bins: Vec<Vec<([f32; 3], [f64; 2])>> = vec![Vec::new(); BINS];
    for p in &buf.data {
        let x: [f64; 3] = std::array::from_fn(|c| normalised(l, t, c, p[c] as f64));
        let (lo, hi) = x
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        if hi - lo < 0.1 && (0.03..0.97).contains(&x[1]) {
            bins[((x[1] * BINS as f64) as usize).min(BINS - 1)]
                .push((*p, [x[0] - x[1], x[2] - x[1]]));
        }
    }
    let min_count = (buf.data.len() / 500).max(8);
    let steps: Vec<[f64; 3]> = bins
        .into_iter()
        .filter(|b| b.len() >= min_count)
        .map(|b| {
            neutral_cluster(&b, min_count).unwrap_or_else(|| {
                std::array::from_fn(|c| median(b.iter().map(|p| p.0[c] as f64).collect()))
            })
        })
        .collect();
    let mut steps = steps;
    if steps.len() < 4 {
        return None;
    }
    // A step whose near-neutral pixels are mostly one coloured object sits
    // off the axis: drop the worst step while it is further off than the
    // rest justify (EP 0 612 183's band around the axis).
    let mut fit = line_fit(&steps);
    while steps.len() > 4 {
        let off: Vec<f64> = steps
            .iter()
            .map(|s| [0, 2].map(|c| (s[c] - fit[c].0 - fit[c].1 * s[1]).abs()))
            .map(|[r, b]| r.max(b))
            .collect();
        let (worst, &max) = off
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        if max <= (3.0 * 1.4826 * median(off.clone())).max(0.02) {
            break;
        }
        steps.remove(worst);
        fit = line_fit(&steps);
    }
    let n = steps.len() as f64;
    let mut axis = NeutralAxis {
        fit,
        centre: std::array::from_fn(|c| steps.iter().map(|s| s[c]).sum::<f64>() / n),
        steps: steps.len(),
        bend: [0.0; 3],
        basis: [0.0; 3],
    };
    if steps.len() >= BEND_STEPS {
        let m = axis.centre[1];
        let x: Vec<f64> = steps.iter().map(|s| s[1] - m).collect();
        let x2: f64 = x.iter().map(|v| v * v).sum();
        let x3: f64 = x.iter().map(|v| v * v * v).sum();
        if x2 > 1e-6 {
            axis.basis = [m, x3 / x2, x2 / n];
            let p: Vec<f64> = steps.iter().map(|s| axis.p(s[1])).collect();
            let pp: f64 = p.iter().map(|v| v * v).sum();
            // Bend only as far as the steps reach across green's range: a
            // curve fitted to part of the range must not be extrapolated.
            let (g0, g1) = steps
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s[1]), b.max(s[1])));
            let reach = (g1 - g0) / (l[1].hi - l[1].lo).max(1e-3);
            let trust = ((reach - 0.5) / 0.3).clamp(0.0, 1.0);
            if pp > 1e-12 {
                for c in [0, 2] {
                    axis.bend[c] =
                        trust * steps.iter().zip(&p).map(|(s, p)| s[c] * p).sum::<f64>() / pp;
                }
            }
        }
    }
    Some(axis)
}

/// The grey of one tonal step: the cluster of near-neutral pixels around
/// the current axis, found by shifting a shrinking window from the axis to
/// the densest colour nearby. A coloured surface that is lit across many
/// tones (skin, sand, wood) can outnumber the greys in every step and pull
/// a plain median onto itself; the window stays on the greys as long as
/// they form a cluster of their own. Median densities of the cluster, or
/// `None` when no cluster of `min_count / 2` pixels sits on the axis or at
/// the step's median colour (the step then takes its plain median).
fn neutral_cluster(px: &[([f32; 3], [f64; 2])], min_count: usize) -> Option<[f64; 3]> {
    let inside = |centre: [f64; 2], h: f64| {
        px.iter()
            .filter(move |(_, o)| (o[0] - centre[0]).abs() < h && (o[1] - centre[1]).abs() < h)
    };
    let shift = |mut centre: [f64; 2], hs: &[f64]| {
        for &h in hs {
            let (sum, n) = inside(centre, h).fold(([0.0; 2], 0usize), |(s, n), (_, o)| {
                ([s[0] + o[0], s[1] + o[1]], n + 1)
            });
            if n == 0 {
                break;
            }
            centre = sum.map(|v| v / n as f64);
        }
        centre
    };
    let enough = |n: usize| n >= (min_count / 2).max(8);
    // From the axis; when no greys sit near it, from the step's median.
    let mut centre = shift([0.0; 2], &[0.03, 0.03, 0.02, 0.02]);
    if !enough(inside(centre, 0.02).count()) {
        let m = [0, 1].map(|k| median(px.iter().map(|(_, o)| o[k]).collect()));
        centre = shift(m, &[0.05, 0.03, 0.02, 0.02]);
    }
    let cluster: Vec<[f32; 3]> = inside(centre, 0.02).map(|(p, _)| *p).collect();
    enough(cluster.len())
        .then(|| std::array::from_fn(|c| median(cluster.iter().map(|p| p[c] as f64).collect())))
}

/// Least-squares lines `D_c = a + b · D_green` through tonal steps.
fn line_fit(steps: &[[f64; 3]]) -> [(f64, f64); 3] {
    let n = steps.len() as f64;
    std::array::from_fn(|c| {
        let mx = steps.iter().map(|s| s[1]).sum::<f64>() / n;
        let my = steps.iter().map(|s| s[c]).sum::<f64>() / n;
        let sxx: f64 = steps.iter().map(|s| (s[1] - mx).powi(2)).sum();
        let sxy: f64 = steps.iter().map(|s| (s[1] - mx) * (s[c] - my)).sum();
        let b = if sxx > 1e-9 { sxy / sxx } else { 1.0 };
        (my - b * mx, b)
    })
}

/// Normalised density (0 prints black … 1 prints white).
fn normalised(l: &Levels, t: ImageType, c: usize, d: f64) -> f64 {
    let x = l[c].normalise(d);
    if t == ImageType::Positive { 1.0 - x } else { x }
}

/// Mean density of the image pixels (gray world), and of the pixels that
/// are near-neutral under `l`.
fn image_means(buf: &Negative, l: &Levels, t: ImageType) -> ([f64; 3], Option<[f64; 3]>) {
    let (mut all, mut grey) = (([0.0; 3], 0usize), ([0.0; 3], 0usize));
    for p in &buf.data {
        let d = p.map(|v| v as f64);
        let x: [f64; 3] = std::array::from_fn(|c| normalised(l, t, c, d[c]));
        if !x.iter().all(|v| (0.02..0.98).contains(v)) {
            continue;
        }
        let spread =
            x.iter().fold(f64::MIN, |a, &b| a.max(b)) - x.iter().fold(f64::MAX, |a, &b| a.min(b));
        for (acc, ok) in [(&mut all, true), (&mut grey, spread < 0.1)] {
            if ok {
                for c in 0..3 {
                    acc.0[c] += d[c];
                }
                acc.1 += 1;
            }
        }
    }
    let mean = |(v, n): ([f64; 3], usize)| (n > 0).then(|| v.map(|x| x / n as f64));
    let mid = [0, 1, 2].map(|c| l[c].mid);
    (mean(all).unwrap_or(mid), mean(grey))
}

/// White balance (temp, tint) that prints density `d` neutral.
fn wb_for_density(l: &Levels, t: ImageType, d: [f64; 3]) -> (f32, f32) {
    curve::balance_wb(std::array::from_fn(|c| normalised(l, t, c, d[c])))
}

/// Auto WB candidates from the grey and mean densities.
pub(super) fn auto_wb_from(
    l: &Levels,
    t: ImageType,
    grey: [f64; 3],
    mean: [f64; 3],
    confidence: f32,
) -> AutoWb {
    let neutral = wb_for_density(l, t, grey);
    AutoWb {
        neutral,
        warm: (neutral.0 + 6.0, neutral.1 + 1.5),
        cool: (neutral.0 - 6.0, neutral.1),
        avg: wb_for_density(l, t, mean),
        grey,
        mean,
        confidence,
    }
}

/// Auto colour balance. Auto-Neutral prints the image's neutral axis grey
/// at its median tone; without a neutral axis it falls back to the mean of
/// the near-neutral pixels, then to the channel medians, with a confidence
/// that says so. Auto-AVG is the plain gray-world mean of all pixels.
pub fn auto_wb(buf: &Negative, l: &Levels, axis: Option<&NeutralAxis>, t: ImageType) -> AutoWb {
    let (mean, near) = image_means(buf, l, t);
    let (grey, confidence) = match (axis, near) {
        (Some(a), _) => (a.at(l[1].mid), a.steps as f32 / 10.0),
        (None, Some(g)) => (g, 0.2),
        (None, None) => ([0, 1, 2].map(|c| l[c].mid), 0.0),
    };
    auto_wb_from(l, t, grey, mean, confidence)
}

/// Levels that Edit Only frames get instead of an analysis.
pub fn edit_only_levels() -> Levels {
    [ChannelLevels {
        lo: 0.0,
        hi: 1.0,
        mid: 0.5,
        bow: 0.0,
    }; 3]
}

/// Full conversion analysis of a prepared negative. Edit Only frames skip it.
pub fn analyze(neg: &Negative, s: &Settings, base: [f32; 3], ev: Option<f64>) -> Analysis {
    analyze_skin(neg, s, base, ev, true)
}

/// [`analyze`], optionally without keying the midtone on skin.
pub(super) fn analyze_skin(
    neg: &Negative,
    s: &Settings,
    base: [f32; 3],
    ev: Option<f64>,
    use_skin: bool,
) -> Analysis {
    let (mut levels, auto_wb, axis, skin) = if s.image_type == ImageType::EditOnly {
        (edit_only_levels(), AutoWb::default(), None, None)
    } else {
        let buf = analysis_buffer(neg, s);
        let (levels, axis) = levels_from_buffer(&buf, s.image_type);
        let wb = auto_wb(&buf, &levels, axis.as_ref(), s.image_type);
        let skin = (use_skin && s.image_type == ImageType::Negative)
            .then(|| {
                let f = (SKIN_RANGE / (levels[1].hi - levels[1].lo).max(1e-3)).max(1.0);
                let wide = levels.map(|c| ChannelLevels {
                    hi: c.lo + (c.hi - c.lo) * f,
                    ..c
                });
                // Back to the frame's own levels.
                skin::find(&buf, &wide).map(|sk| SkinTone {
                    tone: levels[1].normalise(wide[1].density(sk.tone)),
                    ..sk
                })
            })
            .flatten();
        (levels, wb, axis, skin)
    };
    if let Some(sk) = &skin {
        levels = skin::keyed(&levels, sk);
    }
    Analysis {
        levels,
        auto_wb,
        base,
        key: s.analysis_key(),
        ev,
        axis,
        skin,
    }
}

/// (temp, tint) for a WB dropdown choice; `None` keeps the current values.
pub fn wb_for_mode(mode: WbMode, a: &AutoWb) -> Option<(f32, f32)> {
    if let Some((magenta, yellow)) = presets::film_character(mode) {
        return Some((yellow, magenta));
    }
    match mode {
        WbMode::AutoNeutral => Some(a.neutral),
        WbMode::AutoWarm => Some(a.warm),
        WbMode::AutoCool => Some(a.cool),
        WbMode::AutoAvg => Some(a.avg),
        WbMode::AutoMix => Some(((a.neutral.0 + a.warm.0) / 2.0, a.neutral.1)),
        _ => None,
    }
}

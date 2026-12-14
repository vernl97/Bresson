use serde::{Deserialize, Serialize};

use super::super::Negative;
use crate::engine::curve::{self, Levels};
use crate::engine::pipeline::roll::median;
use crate::engine::settings::ImageType;

/// One near-neutral pixel: its channel densities and colour offset.
type Pixel = ([f32; 3], [f64; 2]);

/// Fewest tonal steps from which a frame's neutral axis may bend.
pub(crate) const BEND_STEPS: usize = 6;
/// Largest departure (D) of a neutral curve from its straight line.
const MAX_BEND_D: f64 = 0.05;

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
    pub(crate) fn at(&self, g: f64) -> [f64; 3] {
        std::array::from_fn(|c| self.fit[c].0 + self.fit[c].1 * g + self.bend[c] * self.p(g))
    }
}

/// The `ChannelLevels::bow` of a neutral curve with curvature `bend`
/// (density per D² of green) over green span `span_g` and channel span
/// `span_c`, bounded so the curve stays within [`MAX_BEND_D`] of the line.
pub(crate) fn bow_for(bend: f64, span_g: f64, span_c: f64) -> f64 {
    let span_c = span_c.max(1e-3);
    let limit = curve::MAX_BOW.min(4.0 * MAX_BEND_D / span_c);
    (-bend * span_g * span_g / span_c).clamp(-limit, limit)
}

/// Per-channel level constants hoisted once per pass. [`Norm::at`] performs
/// exactly the arithmetic of [`ChannelLevels::normalise`] followed by the
/// positive inversion in [`normalised`](super::wb::normalised).
#[derive(Clone, Copy)]
struct Norm {
    lo: f64,
    span: f64,
    q: f64,
    flip: bool,
}

impl Norm {
    fn for_levels(l: &Levels, t: ImageType) -> [Self; 3] {
        l.map(|c| Self {
            lo: c.lo,
            span: (c.hi - c.lo).max(1e-6),
            q: c.bow.clamp(-curve::MAX_BOW, curve::MAX_BOW),
            flip: t == ImageType::Positive,
        })
    }

    fn at(&self, d: f64) -> f64 {
        let y = (d - self.lo) / self.span;
        let q = self.q;
        let x = if q.abs() < 1e-9 {
            y
        } else if y <= 0.0 {
            y / (1.0 + q)
        } else if y >= 1.0 {
            1.0 + (y - 1.0) / (1.0 - q)
        } else {
            let b = 1.0 + q;
            2.0 * y / (b + (b * b - 4.0 * q * y).max(0.0).sqrt())
        };
        if self.flip { 1.0 - x } else { x }
    }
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
pub(super) fn neutral_axis(buf: &Negative, l: &Levels, t: ImageType) -> Option<NeutralAxis> {
    const BINS: usize = 10;
    const CHUNK: usize = 16384;
    let norms = Norm::for_levels(l, t);
    // Near-neutral pixels per tonal step, with their colour offset from the
    // current axis (red and blue against green, normalised). Each chunk keeps
    // buffer order within every bin; bins are joined in chunk order so the
    // clustering below sees the exact serial pixel order.
    use rayon::prelude::*;
    let parts: Vec<[Vec<Pixel>; BINS]> = buf
        .data
        .par_chunks(CHUNK)
        .map(|chunk| {
            let mut bins: [Vec<Pixel>; BINS] =
                std::array::from_fn(|_| Vec::with_capacity(chunk.len() / (4 * BINS)));
            for p in chunk {
                let x: [f64; 3] = std::array::from_fn(|c| norms[c].at(p[c] as f64));
                let (lo, hi) = x
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
                if hi - lo < 0.1 && (0.03..0.97).contains(&x[1]) {
                    bins[((x[1] * BINS as f64) as usize).min(BINS - 1)]
                        .push((*p, [x[0] - x[1], x[2] - x[1]]));
                }
            }
            bins
        })
        .collect();
    let mut lens = [0usize; BINS];
    for part in &parts {
        for (b, v) in part.iter().enumerate() {
            lens[b] += v.len();
        }
    }
    let mut bins: [Vec<Pixel>; BINS] = std::array::from_fn(|b| Vec::with_capacity(lens[b]));
    for part in parts {
        for (b, v) in part.into_iter().enumerate() {
            bins[b].extend(v);
        }
    }
    let min_count = (buf.data.len() / 500).max(8);
    // The steps are independent: cluster the bins in parallel, in order.
    let steps: Vec<[f64; 3]> = bins
        .into_par_iter()
        .filter(|b| b.len() >= min_count)
        .map(|b| {
            neutral_cluster(&b, min_count).unwrap_or_else(|| {
                let mut scratch = Vec::with_capacity(b.len());
                std::array::from_fn(|c| median_of(&mut scratch, b.iter().map(|p| p.0[c] as f64)))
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
    // One buffer for every channel median of this step.
    let mut scratch: Vec<f64> = Vec::with_capacity(px.len());
    // From the axis; when no greys sit near it, from the step's median.
    let mut centre = shift([0.0; 2], &[0.03, 0.03, 0.02, 0.02]);
    if !enough(inside(centre, 0.02).count()) {
        let m = [0, 1].map(|k| median_of(&mut scratch, px.iter().map(|(_, o)| o[k])));
        centre = shift(m, &[0.05, 0.03, 0.02, 0.02]);
    }
    let cluster: Vec<[f32; 3]> = inside(centre, 0.02).map(|(p, _)| *p).collect();
    enough(cluster.len()).then(|| {
        std::array::from_fn(|c| median_of(&mut scratch, cluster.iter().map(|p| p[c] as f64)))
    })
}

/// [`median`] over a reused buffer: clears `scratch`, fills it with `values`
/// and takes the middle value (reordering it), so the three channel medians
/// of a step allocate once between them instead of once each.
fn median_of(scratch: &mut Vec<f64>, values: impl Iterator<Item = f64>) -> f64 {
    scratch.clear();
    scratch.extend(values);
    let n = scratch.len();
    if n == 0 {
        return 0.0;
    }
    let mid = n / 2;
    let (left, &mut hi, _) = scratch.select_nth_unstable_by(mid, f64::total_cmp);
    if n % 2 == 1 {
        hi
    } else {
        let lo = left.iter().copied().max_by(f64::total_cmp).unwrap();
        (lo + hi) / 2.0
    }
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

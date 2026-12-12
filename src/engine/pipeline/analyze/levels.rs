use super::super::Negative;
use super::axis::{NeutralAxis, bow_for, neutral_axis};
use super::window::{opaque_density, quantile};
use crate::engine::curve::{ChannelLevels, Levels};
use crate::engine::presets;
use crate::engine::settings::ImageType;

/// Density range of each channel: exact quantiles at the clip thresholds
/// and the median, independently per channel.
pub(crate) fn channel_quantiles(buf: &Negative, t: ImageType) -> Levels {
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
pub(crate) const DARK_SHARE: f64 = 0.25;
/// Density range (D) between a frame's 97th percentile and its white end
/// that marks the area above the white-end cap as a lit subject.
const LIT_SPREAD: f64 = 0.1;

/// Smallest green density range a negative is printed over. Real scans
/// span 0.6–1.0 D (10th–90th percentile of 189 frames) and underexposed
/// night scenes from 0.3 D; nearly unexposed frames reach only 0.1 D.
pub(crate) const MIN_RANGE: f64 = 0.3;

/// Smallest green density range skin is looked for in: a frame mostly at
/// its black end (a flash at night) has its white end capped close to the
/// black, with a flashed face far beyond it.
pub(super) const SKIN_RANGE: f64 = 0.8;

/// Analysed levels: green's own density range, with red and blue placed on
/// the image's neutral axis (see [`neutral_axis`](super::axis::neutral_axis))
/// so their slopes match the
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

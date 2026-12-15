use super::super::Negative;
use super::axis::{NeutralAxis, bow_for, neutral_axis};
use super::window::{opaque_from_minima, quantile_index};
use crate::engine::curve::{ChannelLevels, Levels};
use crate::engine::presets;
use crate::engine::settings::ImageType;

/// Values at `q_lo <= q_mid <= q_hi` of `v`, partitioning each next cut only
/// inside the slice the previous one left. The same order statistics three
/// [`quantile`](super::window::quantile) calls report, with less work.
fn quantiles3(v: &mut [f32], q_lo: f64, q_mid: f64, q_hi: f64) -> (f64, f64, f64) {
    let n = v.len();
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let (i_lo, i_mid, i_hi) = (
        quantile_index(n, q_lo),
        quantile_index(n, q_mid),
        quantile_index(n, q_hi),
    );
    let (_, at_lo, right) = v.select_nth_unstable_by(i_lo, f32::total_cmp);
    let lo = *at_lo as f64;
    let (mid, right) = if i_mid > i_lo {
        let (_, at_mid, right) = right.select_nth_unstable_by(i_mid - i_lo - 1, f32::total_cmp);
        (*at_mid as f64, right)
    } else {
        (lo, right)
    };
    let hi = if i_hi > i_mid {
        let (_, at_hi, _) = right.select_nth_unstable_by(i_hi - i_mid - 1, f32::total_cmp);
        *at_hi as f64
    } else {
        mid
    };
    (lo, mid, hi)
}

const SCAN_CHUNK: usize = 16384;
type ChannelScan = ([Vec<f32>; 3], Vec<f32>);

struct Scanned {
    /// Film pixels' densities, one vector per channel, in buffer order.
    ch: [Vec<f32>; 3],
    /// Per-pixel minimum over the whole buffer (negative analysis only).
    minima: Vec<f32>,
}

/// Scan the buffer in ordered chunks: the film-pixel channels and, for
/// negatives, the per-pixel minima [`opaque_from_minima`] needs. Each chunk
/// collects locally and chunks are joined in buffer order.
fn scan_channels(buf: &Negative, t: ImageType) -> Scanned {
    let negative = t == ImageType::Negative;
    use rayon::prelude::*;
    let parts: Vec<ChannelScan> = buf
        .data
        .par_chunks(SCAN_CHUNK)
        .map(|chunk| {
            let mut ch: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::with_capacity(chunk.len()));
            let mut minima = if negative {
                Vec::with_capacity(chunk.len())
            } else {
                Vec::new()
            };
            for p in chunk {
                if negative {
                    minima.push(p[0].min(p[1]).min(p[2]));
                    // On a negative nothing in the image is thinner than the
                    // film base: such pixels are flare or light past the film,
                    // not shadows.
                    if !p.iter().all(|&d| d > -0.03) {
                        continue;
                    }
                }
                for (v, d) in ch.iter_mut().zip(p) {
                    v.push(*d);
                }
            }
            (ch, minima)
        })
        .collect();
    let mut ch: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::with_capacity(buf.data.len()));
    let mut minima = if negative {
        Vec::with_capacity(buf.data.len())
    } else {
        Vec::new()
    };
    for (part, min) in parts {
        for c in 0..3 {
            ch[c].extend_from_slice(&part[c]);
        }
        minima.extend_from_slice(&min);
    }
    Scanned { ch, minima }
}

/// Exact quantiles at the clip thresholds and the median, per channel, from
/// the scanned channel vectors.
fn quantiles_from(ch: &mut [Vec<f32>; 3], t: ImageType) -> Levels {
    let (white_t, black_t) = presets::clip_thresholds(t);
    // Negatives print thin black, positives print thin white.
    let (lo_q, hi_q) = match t {
        ImageType::Positive => (white_t, 1.0 - black_t),
        _ => (black_t, 1.0 - white_t),
    };
    let mut levels: [ChannelLevels; 3] = [ChannelLevels {
        lo: 0.0,
        hi: 0.0,
        mid: 0.0,
        bow: 0.0,
    }; 3];
    {
        use rayon::prelude::*;
        ch.as_mut_slice()
            .par_iter_mut()
            .zip(levels.as_mut_slice().par_iter_mut())
            .for_each(|(v, out)| {
                let (lo, mid, hi) = quantiles3(v, lo_q, 0.5, hi_q);
                *out = ChannelLevels {
                    lo,
                    hi: hi.max(lo + 0.05),
                    mid,
                    bow: 0.0,
                };
            });
    }
    levels
}

/// Density range of each channel: exact quantiles at the clip thresholds
/// and the median, independently per channel.
#[cfg(test)]
pub(crate) fn channel_quantiles(buf: &Negative, t: ImageType) -> Levels {
    let mut scan = scan_channels(buf, t);
    quantiles_from(&mut scan.ch, t)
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
    let mut scan = scan_channels(buf, t);
    let mut l = quantiles_from(&mut scan.ch, t);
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
        let opaque = opaque_from_minima(scan.minima);
        // Green of the film pixels below the opaque density, reusing the
        // already-scanned green vector instead of scanning the buffer again.
        let v = &mut scan.ch[1];
        v.retain(|&d| d < opaque);
        // The 99.95th percentile only has to be sought above the 97th.
        let (top, hi) = if v.is_empty() {
            (0.0, 0.0)
        } else {
            let n = v.len();
            let (i_top, i_hi) = (quantile_index(n, 0.97), quantile_index(n, 0.9995));
            let (_, at_top, above) = v.select_nth_unstable_by(i_top, f32::total_cmp);
            let top = *at_top as f64;
            let hi = if i_hi > i_top {
                let (_, at_hi, _) = above.select_nth_unstable_by(i_hi - i_top - 1, f32::total_cmp);
                *at_hi as f64
            } else {
                top
            };
            (top, hi)
        };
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

#[cfg(test)]
mod tests {
    use super::super::window::quantile;
    use super::*;

    /// The shrinking partition reports the same order statistics as three
    /// separate `quantile` calls, each of which reorders the whole buffer.
    #[test]
    fn quantiles3_matches_three_quantile_calls() {
        // Small deterministic LCG, so the test needs no dependency.
        let mut state = 0x2545_f491u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        for n in [0usize, 1, 2, 3, 4, 17, 2000] {
            let v: Vec<f32> = (0..n).map(|_| next()).collect();
            for (lo_q, hi_q) in [(5.0e-4, 1.0 - 1.0e-4), (1.0e-4, 1.0 - 1.0e-4)] {
                let (lo, mid, hi) = quantiles3(&mut v.clone(), lo_q, 0.5, hi_q);
                let (mut a, mut b, mut c) = (v.clone(), v.clone(), v.clone());
                assert_eq!(lo.to_bits(), quantile(&mut a, lo_q).to_bits(), "n {n}");
                assert_eq!(mid.to_bits(), quantile(&mut b, 0.5).to_bits(), "n {n}");
                assert_eq!(hi.to_bits(), quantile(&mut c, hi_q).to_bits(), "n {n}");
            }
        }
    }
}

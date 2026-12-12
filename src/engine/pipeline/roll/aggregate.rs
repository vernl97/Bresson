use serde::{Deserialize, Serialize};

use super::super::analyze::{BEND_STEPS, auto_wb_from};
use super::super::{Analysis, AutoWb};
use super::balance::RollBalance;
use super::exposure::ev_density;
use super::select::LOW_CONFIDENCE;
use super::stats::{median, outliers};
use crate::engine::curve::{ChannelLevels, Levels};

/// A roll built by "Convert as roll".
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RollAggregate {
    /// The roll's levels at one exposure for the whole roll.
    pub levels: Levels,
    pub balance: RollBalance,
    pub auto_wb: AutoWb,
    /// The roll's most common exposure; `None` without exposure data.
    pub common_ev: Option<f64>,
}

/// A frame's neutral axis as (slopes at a grey on it, that grey, bends):
/// the fitted one, or the line through its channel ranges when it had too
/// little near-neutral content. Bends only from enough tonal steps.
fn frame_axis(a: &Analysis) -> ([f64; 3], [f64; 3], Option<[f64; 3]>) {
    match &a.axis {
        Some(x) => {
            let bend = (x.steps >= BEND_STEPS).then_some(x.bend);
            let k = bend.unwrap_or([0.0; 3]);
            // p'(m) = −u at the steps' mean green.
            let slope = std::array::from_fn(|c| x.fit[c].1 - k[c] * x.basis[1]);
            (slope, x.at(x.centre[1]), bend)
        }
        None => {
            let l = &a.levels;
            let span_g = (l[1].hi - l[1].lo).max(1e-3);
            (
                std::array::from_fn(|c| (l[c].hi - l[c].lo) / span_g),
                std::array::from_fn(|c| l[c].mid),
                None,
            )
        }
    }
}

/// Roll aggregation, the way a lab prints a roll: one colour balance for
/// all frames. The channel slopes and crossover belong to the film, so the
/// roll takes the median of the frames' fitted slopes and bends; a single
/// frame's fit also follows its light (open shade turns its shadows blue). The roll's filtration is
/// the median of the frames' axis offsets under those slopes, leaving out
/// frames whose balance is far from the rest (robust outlier test, at
/// least 0.05 D off). Slopes, bends and filtration come only from frames
/// with a neutral axis of their own (all frames when fewer than two have
/// one): a frame without one has only its colour-biased channel ranges to
/// offer. The roll's one-exposure levels take the median green range. With
/// a `common_ev`, frames are first moved onto that exposure. Returns the
/// roll and the excluded frame indices.
pub fn aggregate_roll(frames: &[Analysis], common_ev: Option<f64>) -> (RollAggregate, Vec<usize>) {
    let t = frames[0].key.image_type;
    let shift = |a: &Analysis| match (common_ev, a.ev) {
        (Some(c), Some(e)) => -ev_density(e - c),
        _ => 0.0,
    };
    let axes: Vec<_> = frames
        .iter()
        .map(|a| {
            let (slope, grey, bend) = frame_axis(a);
            (slope, grey.map(|v| v + shift(a)), bend)
        })
        .collect();
    let mut reliable: Vec<usize> = (0..frames.len())
        .filter(|&i| frames[i].auto_wb.confidence >= LOW_CONFIDENCE)
        .collect();
    if reliable.len() < 2 {
        reliable = (0..frames.len()).collect();
    }
    let bends: Vec<[f64; 3]> = reliable.iter().filter_map(|&i| axes[i].2).collect();
    let bend: [f64; 3] = std::array::from_fn(|c| median(bends.iter().map(|b| b[c]).collect()));
    let pivot = median(frames.iter().map(|a| a.levels[1].mid + shift(a)).collect());
    // The bends were measured over the frames' green ranges: half the
    // typical range either side of the pivot.
    let reach = median(
        frames
            .iter()
            .map(|a| (a.levels[1].hi - a.levels[1].lo) / 2.0)
            .collect(),
    );
    // Each frame's slope at its own grey, carried along the roll's bend to
    // the pivot.
    let shape = RollBalance {
        slope: std::array::from_fn(|c| {
            median(
                reliable
                    .iter()
                    .map(|&i| {
                        let (s, g, _) = &axes[i];
                        s[c] - 2.0 * bend[c] * (g[1] - pivot)
                    })
                    .collect(),
            )
        }),
        offset: [0.0; 3],
        bend,
        pivot,
        reach: Some(reach),
    };
    let offsets: Vec<[f64; 3]> = axes.iter().map(|a| shape.through(a.1)).collect();
    let mut excluded: Vec<usize> = Vec::new();
    if reliable.len() >= 3 {
        for c in [0, 2] {
            let v: Vec<f64> = reliable.iter().map(|&i| offsets[i][c]).collect();
            excluded.extend(outliers(&v, 0.05).into_iter().map(|k| reliable[k]));
        }
        excluded.sort_unstable();
        excluded.dedup();
    }
    let kept: Vec<usize> = (0..frames.len())
        .filter(|i| !excluded.contains(i))
        .collect();
    let balanced: Vec<usize> = reliable
        .iter()
        .copied()
        .filter(|i| !excluded.contains(i))
        .collect();
    let balance = RollBalance {
        offset: std::array::from_fn(|c| median(balanced.iter().map(|&i| offsets[i][c]).collect())),
        ..shape
    };
    let green = |f: fn(&ChannelLevels) -> f64| {
        median(
            kept.iter()
                .map(|&i| f(&frames[i].levels[1]) + shift(&frames[i]))
                .collect(),
        )
    };
    let levels = balance.levels(ChannelLevels {
        lo: green(|c| c.lo),
        hi: green(|c| c.hi),
        mid: green(|c| c.mid),
        bow: 0.0,
    });
    let mean: [f64; 3] = std::array::from_fn(|c| {
        kept.iter()
            .map(|&i| frames[i].auto_wb.mean[c] + shift(&frames[i]))
            .sum::<f64>()
            / kept.len() as f64
    });
    let grey = balance.levels(levels[1]).map(|c| c.mid);
    let confidence = kept
        .iter()
        .map(|&i| frames[i].auto_wb.confidence)
        .fold(0.0, f32::max);
    let auto_wb = auto_wb_from(&levels, t, grey, mean, confidence);
    (
        RollAggregate {
            levels,
            balance,
            auto_wb,
            common_ev,
        },
        excluded,
    )
}

use serde::{Deserialize, Serialize};

use super::analyze::{BEND_STEPS, DARK_SHARE, auto_wb_from, bow_for};
use super::{Analysis, AutoWb};
use crate::engine::curve::{ChannelLevels, Levels};
use crate::engine::decode;
use crate::engine::settings::{ImageType, RollMode, Settings};
use crate::engine::sidecar::RollData;

// ---- roll ---------------------------------------------------------------------------

/// A roll's colour balance: every channel's density on the roll's neutral
/// axis, `D_c = offset_c + slope_c · D_green + bend_c · (D_green − pivot)²`.
/// The slopes and bends are the film's (its layers' H&D gamma ratios and
/// crossover), the offsets the roll's filtration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RollBalance {
    pub slope: [f64; 3],
    pub offset: [f64; 3],
    #[serde(default)]
    pub bend: [f64; 3],
    /// Green density the bends are centred on.
    #[serde(default)]
    pub pivot: f64,
    /// How far from the pivot (D of green) the bends were measured; they
    /// level off beyond. `None` follows them everywhere.
    #[serde(default)]
    pub reach: Option<f64>,
}

impl RollBalance {
    /// The bend's departure at green `g`; it levels off beyond its reach
    /// rather than growing without the frames to show it.
    fn bent(&self, c: usize, g: f64) -> f64 {
        let r = self.reach.unwrap_or(f64::INFINITY);
        self.bend[c] * (g - self.pivot).clamp(-r, r).powi(2)
    }

    fn at(&self, c: usize, g: f64) -> f64 {
        self.offset[c] + self.slope[c] * g + self.bent(c, g)
    }

    /// Offsets that put the axis through the grey `point`.
    fn through(&self, point: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|c| point[c] - self.slope[c] * point[1] - self.bent(c, point[1]))
    }

    /// Levels for green levels `g`, red and blue on the roll's axis.
    pub(super) fn levels(&self, g: ChannelLevels) -> Levels {
        std::array::from_fn(|c| {
            let (lo, hi) = (
                self.at(c, g.lo),
                self.at(c, g.hi).max(self.at(c, g.lo) + 0.05),
            );
            ChannelLevels {
                lo,
                hi,
                mid: self.at(c, g.mid),
                bow: bow_for(self.bend[c], g.hi - g.lo, hi - lo),
            }
        })
    }

    /// The same balance for a scan `d` denser in every channel.
    fn shifted(&self, d: f64) -> Self {
        Self {
            offset: std::array::from_fn(|c| self.offset[c] + d * (1.0 - self.slope[c])),
            pivot: self.pivot + d,
            ..*self
        }
    }
}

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

/// Snap to thirds of a stop.
pub(super) fn round_ev(ev: f64) -> f64 {
    let base = ev.floor();
    let f = ev - base;
    if f <= 1.0 / 6.0 {
        base
    } else if f <= 0.5 {
        base + 1.0 / 3.0
    } else if f <= 5.0 / 6.0 {
        base + 2.0 / 3.0
    } else {
        base + 1.0
    }
}

/// `log2(N²/t) + log2(iso/100)`, rounded to thirds.
pub fn exposure_value(t: f64, n: f64, iso: f64) -> f64 {
    round_ev((n * n / t).log2() + (iso / 100.0).log2())
}

/// The frame's exposure value from its EXIF.
pub fn frame_ev(info: &decode::SourceInfo) -> Option<f64> {
    info.exposure.map(|[t, n, iso]| exposure_value(t, n, iso))
}

/// The most frequent exposure (ties go to the first frame).
pub fn common_ev(frames: &[Analysis]) -> Option<f64> {
    let evs: Vec<f64> = frames.iter().filter_map(|a| a.ev).collect();
    let count = |e: f64| evs.iter().filter(|&&x| (x - e).abs() < 1e-9).count();
    evs.iter()
        .copied()
        .fold(None, |best: Option<f64>, e| match best {
            Some(b) if count(b) >= count(e) => Some(b),
            _ => Some(e),
        })
}

/// Largest exposure difference from the common one; above 1 EV the app
/// asks whether to continue without exposure data.
pub fn ev_spread(frames: &[Analysis], common: f64) -> f64 {
    frames
        .iter()
        .filter_map(|a| a.ev)
        .map(|e| (e - common).abs())
        .fold(0.0, f64::max)
}

/// Density offset of a scan made `ev` stops from the common exposure: one
/// stop less light reads `log10 2` denser against a shared base.
fn ev_density(ev: f64) -> f64 {
    ev * std::f64::consts::LOG10_2
}

fn shift_levels(l: &Levels, d: f64) -> Levels {
    l.map(|c| ChannelLevels {
        lo: c.lo + d,
        hi: c.hi + d,
        mid: c.mid + d,
        ..c
    })
}

pub(super) fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Indices of outliers in `v`: further from the median than 3.5 robust
/// standard deviations (1.4826 · MAD), and at least `floor` away.
fn outliers(v: &[f64], floor: f64) -> Vec<usize> {
    let m = median(v.to_vec());
    let mad = median(v.iter().map(|x| (x - m).abs()).collect());
    let limit = (3.5 * 1.4826 * mad).max(floor);
    (0..v.len()).filter(|&i| (v[i] - m).abs() > limit).collect()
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

/// Below this auto WB confidence a frame's own colour balance is not
/// trusted; from [`HIGH_CONFIDENCE`] it is trusted fully, and in between
/// the frame's balance is blended with the roll's.
pub const LOW_CONFIDENCE: f32 = 0.4;
pub(super) const HIGH_CONFIDENCE: f32 = 0.6;

/// How far Lab mode trusts a frame's own colour balance (0..1).
pub(super) fn lab_trust(f: &Analysis) -> f64 {
    ((f.auto_wb.confidence - LOW_CONFIDENCE) / (HIGH_CONFIDENCE - LOW_CONFIDENCE)).clamp(0.0, 1.0)
        as f64
}

/// The roll's balance moved onto this frame's scan exposure.
fn roll_balance_for(frame: Option<&Analysis>, roll: &RollData) -> (RollBalance, f64) {
    let d = match (roll.common_ev, frame.and_then(|a| a.ev)) {
        (Some(c), Some(e)) => ev_density(e - c),
        _ => 0.0,
    };
    (roll.balance.shifted(d), d)
}

/// Median position (share of the range) up to which a frame is mostly fog:
/// below it its thinnest density is film base and fog, not scene.
const FOG_SHARE: f64 = 0.1;

/// The roll's balance at a frame's own green levels (Lab mode). A frame
/// that is mostly fog (a thin night frame) keeps its own black point in
/// red and blue: its thinnest density is fog over the base, which must
/// print neutral, while the roll's offset is measured on other frames whose
/// scan read the base slightly differently (up to 0.06 D per channel). The
/// shift fades out as the median rises to [`DARK_SHARE`] of the range.
fn roll_levels_at(balance: &RollBalance, f: &Analysis) -> Levels {
    let mut l = balance.levels(f.levels[1]);
    let g = f.levels[1];
    let share = (g.mid - g.lo) / (g.hi - g.lo).max(1e-6);
    let fog = ((DARK_SHARE - share) / (DARK_SHARE - FOG_SHARE)).clamp(0.0, 1.0);
    if fog > 0.0 && f.key.image_type == ImageType::Negative {
        for c in [0, 2] {
            let d = fog * (f.levels[c].lo - l[c].lo);
            (l[c].lo, l[c].hi, l[c].mid) = (l[c].lo + d, l[c].hi + d, l[c].mid + d);
        }
    }
    l
}

/// Pick the levels a frame renders with: its own analysis, or the roll's.
/// In Lab mode a frame with a reliable neutral axis prints exactly as it
/// would alone (the light changes from frame to frame: daylight, shade,
/// tungsten); one with too few neutral tones to judge takes the film's
/// slopes and the roll's balance at its own density range, and in between
/// the two are blended. Darkroom mode prints every frame with the roll's
/// one balance and one exposure.
pub fn levels_for(
    s: &Settings,
    frame: Option<&Analysis>,
    roll: Option<&RollData>,
) -> Option<Levels> {
    let Some(roll) = roll.filter(|_| s.use_roll) else {
        return frame.map(|a| a.levels);
    };
    let (balance, d) = roll_balance_for(frame, roll);
    let Some(f) = frame.filter(|_| s.roll_mode == RollMode::Lab) else {
        return Some(balance.levels(shift_levels(&roll.levels, d)[1]));
    };
    let trust = lab_trust(f);
    let from_roll = roll_levels_at(&balance, f);
    let mix = |a: f64, b: f64| a + trust * (b - a);
    Some(std::array::from_fn(|c| {
        let (r, o) = (from_roll[c], f.levels[c]);
        ChannelLevels {
            lo: mix(r.lo, o.lo),
            hi: mix(r.hi, o.hi),
            mid: mix(r.mid, o.mid),
            bow: mix(r.bow, o.bow),
        }
    }))
}

/// The auto WB candidates for the levels [`levels_for`] gives: the frame's
/// own, the roll's in Darkroom mode, and in Lab mode the frame's grey
/// blended with the roll's as far as the frame is trusted.
pub fn auto_wb_for(
    s: &Settings,
    frame: Option<&Analysis>,
    roll: Option<&RollData>,
) -> Option<AutoWb> {
    let Some(roll) = roll.filter(|_| s.use_roll) else {
        return frame.map(|a| a.auto_wb);
    };
    let Some(f) = frame.filter(|_| s.roll_mode == RollMode::Lab) else {
        return roll.auto_wb.or_else(|| frame.map(|a| a.auto_wb));
    };
    let trust = lab_trust(f);
    if trust >= 1.0 {
        return Some(f.auto_wb);
    }
    let l = levels_for(s, Some(f), Some(roll))?;
    let (balance, _) = roll_balance_for(frame, roll);
    let roll_grey = roll_levels_at(&balance, f).map(|c| c.mid);
    let grey = std::array::from_fn(|c| roll_grey[c] + trust * (f.auto_wb.grey[c] - roll_grey[c]));
    Some(auto_wb_from(
        &l,
        f.key.image_type,
        grey,
        f.auto_wb.mean,
        f.auto_wb.confidence,
    ))
}

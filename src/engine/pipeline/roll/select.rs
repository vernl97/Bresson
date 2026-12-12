use super::super::analyze::{DARK_SHARE, auto_wb_from};
use super::super::{Analysis, AutoWb};
use super::balance::RollBalance;
use super::exposure::ev_density;
use crate::engine::curve::{ChannelLevels, Levels};
use crate::engine::settings::{ImageType, RollMode, Settings};
use crate::engine::sidecar::RollData;

fn shift_levels(l: &Levels, d: f64) -> Levels {
    l.map(|c| ChannelLevels {
        lo: c.lo + d,
        hi: c.hi + d,
        mid: c.mid + d,
        ..c
    })
}

/// Below this auto WB confidence a frame's own colour balance is not
/// trusted; from [`HIGH_CONFIDENCE`] it is trusted fully, and in between
/// the frame's balance is blended with the roll's.
pub const LOW_CONFIDENCE: f32 = 0.4;
pub(crate) const HIGH_CONFIDENCE: f32 = 0.6;

/// How far Lab mode trusts a frame's own colour balance (0..1).
pub(crate) fn lab_trust(f: &Analysis) -> f64 {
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

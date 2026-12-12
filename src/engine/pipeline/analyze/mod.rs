//! Frame analysis: edges trimmed off the analysis buffer, per-channel
//! levels, the image's neutral axis and auto white balance.

mod axis;
mod levels;
mod wb;
mod window;

use levels::SKIN_RANGE;

use crate::engine::curve::ChannelLevels;
use crate::engine::settings::{ImageType, Settings};
use crate::engine::skin::{self, SkinTone};

use super::{Analysis, AutoWb, Negative};

pub use axis::NeutralAxis;
pub use levels::levels_from_buffer;
pub use wb::{auto_wb, edit_only_levels, wb_for_mode};
pub use window::analysis_buffer;

pub(super) use axis::{BEND_STEPS, bow_for};
pub(super) use levels::DARK_SHARE;
#[cfg(test)]
pub(super) use levels::{MIN_RANGE, channel_quantiles};
pub(super) use wb::auto_wb_from;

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

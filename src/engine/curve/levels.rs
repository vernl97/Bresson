//! Per-channel density ranges and the shaped/channel curves over them:
//! the neutral curve ([`ChannelLevels`]), the tone helpers, and the
//! per-channel curve ([`ChannelCurve`]) that settings produce.

mod bump;
mod channel;
mod neutral;
mod tone;

pub(super) use channel::ChannelCurve;
pub use neutral::{ChannelLevels, Levels, MAX_BOW};
pub(super) use tone::{ToneCurve, rgb_tone};

/// Log exposure range of the paper between printed white and printed black
/// (ISO R ≈ 105, a grade-2 paper): the span print exposure and filtration
/// move along.
pub const PAPER_RANGE: f64 = 1.05;
/// Print tone (before the tone profile) one stop of print time moves: what
/// dodge & burn adds per stop, exactly as `print_exposure` does.
pub const PRINT_TONE_PER_STOP: f32 = (std::f64::consts::LOG10_2 / PAPER_RANGE) as f32;
/// One CC unit of printing filtration, in log exposure.
pub const CC: f64 = 0.01;

/// Density range the lookup tables cover.
pub const LUT_DMIN: f64 = -0.5;
pub const LUT_DMAX: f64 = 4.5;
pub const LUT_SIZE: usize = 8192;
/// Span of print tone (0 = black, 1 = white, before the tone profile)
/// the profile table covers; strong tone edits reach past 0..1.
pub const PROFILE_XMIN: f64 = -0.5;
pub const PROFILE_XMAX: f64 = 1.5;

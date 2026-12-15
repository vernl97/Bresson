//! Roll analysis: one colour balance and exposure for a whole roll.

mod aggregate;
mod balance;
mod exposure;
mod select;
mod stats;

pub use aggregate::aggregate_roll;
pub use balance::RollBalance;
pub use exposure::{common_ev, ev_spread, frame_ev};
pub(crate) use exposure::{common_ev_values, ev_spread_values};
pub use select::{auto_wb_for, levels_for};

#[cfg(test)]
pub use aggregate::RollAggregate;
#[cfg(test)]
pub use exposure::exposure_value;
#[cfg(test)]
pub(super) use exposure::round_ev;
#[cfg(test)]
pub use select::LOW_CONFIDENCE;
#[cfg(test)]
pub(super) use select::{HIGH_CONFIDENCE, lab_trust};
pub(super) use stats::median;

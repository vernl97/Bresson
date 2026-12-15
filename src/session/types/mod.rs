//! GUI-independent session state: frames, rolls, dialogs and progress.
//!
//! Describes what a session holds, not how it is drawn; texture handles stay
//! in the app layer.

mod edit;
mod frame;
mod progress;
mod roll;
mod ui;

pub use super::images::{RenderedImage, RgbaImage};
pub use edit::{EditSection, rotate_insets};
pub use frame::{ConvertTicket, Frame, ProxyState, ShareBatch};
pub use progress::Progress;
pub use roll::{
    AutoConvert, AutoState, ConvertDialog, RollDialog, RollPass, RollState, RollSummary,
};
pub use ui::{GridFilter, Screen, THUMB_SIZE, Toast, View, source_instructions, source_short};

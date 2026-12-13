//! The spot healing tool, laid out like Lightroom's: a Spot Edit panel under the tool
//! strip (Clone / Heal, Size, Opacity, Reset, Close) and a bar under the canvas (Tool
//! Overlay, Visualize Spots, Done). A click heals a speck from the best clean place
//! nearby, and a drag paints a stroke over a hair or a scratch, healed as one spot;
//! the shapes on the canvas move the spot and its source, and a round spot's rim its
//! size. Space-drag pans a zoomed picture. A change only reaches the frame's settings
//! on release, since each one prepares the negative again.

use super::Tool;
use crate::app::NlpApp;
use crate::engine::settings::HealSpot;

mod interact;
mod overlay;
pub(super) mod place;
mod tools;

pub(in crate::app) use crate::session::tools::heal::{
    CLICK_SLOP, Grab, HealDrag, HealEdit, HealPaint, RIM_GRAB, ToolOverlay, radius_of, size_of,
};
pub(super) use crate::session::tools::{CanvasMap, Rect2};
pub(super) use overlay::ring;
pub(super) use place::SpotMap;

impl NlpApp {
    fn edit_spots(&mut self, i: usize, edit: impl FnOnce(&mut Vec<HealSpot>)) {
        let mut s = self.session.frames[i].sc.settings.clone();
        edit(&mut s.heal);
        self.dispatch(crate::session::Action::CommitEdit {
            index: i,
            settings: s,
        });
        self.editor.preview.engine.dirty = true;
    }
}

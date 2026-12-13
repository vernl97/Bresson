//! Placing a spot or stroke from clicked canvas points, and tiny conversions
//! between egui canvas coordinates and the session tools' plain arrays.

use eframe::egui;

use super::*;
use crate::app::NlpApp;

pub(in crate::app::editor) fn rect2(r: egui::Rect) -> Rect2 {
    Rect2::new([r.left(), r.top()], [r.right(), r.bottom()])
}

pub(in crate::app::editor) fn to_pos2(p: [f32; 2]) -> egui::Pos2 {
    egui::pos2(p[0], p[1])
}

pub(in crate::app::editor) fn from_pos2(p: egui::Pos2) -> [f32; 2] {
    [p.x, p.y]
}

/// The negative's `heal::spot_map` and its picture at the current sensitivity.
pub(crate) struct SpotMap {
    pub(super) map: Vec<f32>,
    pub(super) level: f32,
    pub(super) tex: egui::TextureHandle,
}

impl NlpApp {
    /// A new spot through `points` (one for a round spot, more for a painted
    /// stroke), its source found on the picture as healed so far.
    pub(crate) fn place_spot(
        &mut self,
        i: usize,
        points: &[[f32; 2]],
        h: &HealEdit,
        canvas: &CanvasMap,
    ) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        let Some(spot) = crate::session::tools::heal::build_spot(
            &src,
            &self.session.frames[i].sc.settings.heal,
            points,
            h,
            canvas,
        ) else {
            return;
        };
        let n = self.session.frames[i].sc.settings.heal.len();
        self.edit_spots(i, |spots| spots.push(spot));
        if let Some(h) = self.editor.heal_mut() {
            h.selected = Some(n);
        }
    }
}

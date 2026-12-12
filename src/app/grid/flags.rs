//! Pick / reject marks: the flag state changes, their keys, and the
//! hover buttons and header icons that set them.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, pos2, vec2};

use super::widgets::{self, Icon, theme};
use super::{CellAction, FLAG_SIZE, FLAG_TARGET, HEADER_H, NUMBER_W, NlpApp};
use crate::engine::sidecar::Flag;

impl NlpApp {
    /// Mark frames as picked, rejected or neither (as one undo-free step:
    /// flags are not edits).
    pub fn set_flag(&mut self, idx: &[usize], flag: Flag) {
        for &i in idx {
            if self.frames[i].sc.flag != flag {
                self.frames[i].sc.flag = flag;
                self.frames[i].dirty_since = Some(self.time);
            }
        }
    }

    /// Flag the selection from the keyboard. Where the filter then hides it,
    /// move on to the next frame on show, so culling carries on without a click.
    pub fn flag_selection(&mut self, flag: Flag) {
        let idx = self.sel_vec();
        let before = self.shown_frames();
        self.set_flag(&idx, flag);
        let after = self.shown_frames();
        if idx.is_empty() || idx.iter().any(|i| after.contains(i)) {
            return;
        }
        let last = idx
            .iter()
            .filter_map(|i| before.iter().position(|b| b == i))
            .max();
        let next = last.and_then(|k| {
            let later = before[k + 1..].iter().find(|b| after.contains(b));
            later.or(before[..k].iter().rev().find(|b| after.contains(b)))
        });
        self.selected.clear();
        self.active = next.copied();
        if let Some(&n) = next {
            self.selected.insert(n);
            self.anchor = Some(n);
            self.grid.scroll_to = Some(n);
        }
    }

    /// P / X / U pressed this frame.
    pub fn flag_key(ctx: &egui::Context) -> Option<Flag> {
        ctx.input(|i| {
            if i.modifiers.any() {
                return None;
            }
            if i.key_pressed(egui::Key::P) {
                Some(Flag::Pick)
            } else if i.key_pressed(egui::Key::X) {
                Some(Flag::Reject)
            } else if i.key_pressed(egui::Key::U) {
                Some(Flag::None)
            } else {
                None
            }
        })
    }
}

/// Pick and reject buttons in a hovered cell's header; the one clicked.
pub(super) fn hover_buttons(ui: &egui::Ui, i: usize, cell: Rect, flag: Flag) -> Option<CellAction> {
    let mut out = None;
    let (picked, rejected) = (flag == Flag::Pick, flag == Flag::Reject);
    let buttons = [
        (
            Flag::Pick,
            if picked { "Unflag (U)" } else { "Pick (P)" },
            picked,
        ),
        (
            Flag::Reject,
            if rejected { "Unflag (U)" } else { "Reject (X)" },
            rejected,
        ),
    ];
    for (k, (target, tip, on)) in buttons.into_iter().enumerate() {
        let r = flag_slot(cell, k);
        let resp = ui
            .interact(r, ui.id().with(("hover_btn", i, k)), Sense::click())
            .on_hover_text(tip);
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, 3.0, Color32::from_white_alpha(24));
        }
        let idle = if resp.hovered() {
            theme::TEXT
        } else {
            theme::MUTED
        };
        let color = match (on, target) {
            (true, Flag::Pick) => theme::OK,
            (true, _) => theme::ERR,
            _ => idle,
        };
        paint_flag_icon(p, r, target, color, on);
        if resp.clicked() {
            out = Some(CellAction::Flag(if on { Flag::None } else { target }));
        }
    }
    out
}

/// Where the header shows a flag: slot 0 is pick, slot 1 reject.
pub(super) fn flag_slot(cell: Rect, k: usize) -> Rect {
    Rect::from_min_size(
        pos2(
            cell.left() + 8.0 + NUMBER_W + FLAG_TARGET * k as f32,
            cell.top() + (HEADER_H - FLAG_TARGET) / 2.0,
        ),
        vec2(FLAG_TARGET, FLAG_TARGET),
    )
}

/// The pick pennant or the reject cross, in a flag slot.
pub(super) fn paint_flag_icon(
    p: &egui::Painter,
    slot: Rect,
    flag: Flag,
    color: Color32,
    filled: bool,
) {
    let r = Rect::from_center_size(slot.center(), vec2(FLAG_SIZE, FLAG_SIZE));
    if flag == Flag::Pick {
        paint_flag(p, r.shrink(FLAG_SIZE * 0.25), color, filled);
    } else {
        widgets::paint_icon(p, r.shrink(FLAG_SIZE * 0.14), Icon::Reject, color);
    }
}

/// A small pennant flag.
pub(crate) fn paint_flag(p: &egui::Painter, r: Rect, color: Color32, filled: bool) {
    let pole_x = r.left() + r.width() * 0.25;
    let st = egui::Stroke::new(1.5, color);
    p.line_segment([pos2(pole_x, r.top()), pos2(pole_x, r.bottom())], st);
    let pts: Vec<Pos2> = vec![
        pos2(pole_x, r.top()),
        pos2(r.right(), r.top() + r.height() * 0.28),
        pos2(pole_x, r.top() + r.height() * 0.56),
    ];
    if filled {
        p.add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
    } else {
        p.add(egui::Shape::closed_line(pts, st));
    }
}

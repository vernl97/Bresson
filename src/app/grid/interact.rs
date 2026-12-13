//! Grid interaction: the cell's context menu, box (marquee) selection
//! and applying the response of each cell.

use std::collections::BTreeSet;

use eframe::egui::{self, Rect, RichText};

use super::widgets::theme;
use super::{CellAction, NlpApp};
use crate::engine::sidecar::Flag;
use crate::session::Action;

impl NlpApp {
    pub(super) fn cell_aspect(&self, i: usize, negatives: bool) -> f32 {
        let f = &self.session.frames[i];
        let t = if negatives {
            self.textures
                .thumb_neg(&f.path)
                .or_else(|| self.textures.thumb(&f.path))
        } else {
            self.textures.thumb(&f.path)
        };
        match t {
            Some(t) => {
                let s = t.size_vec2();
                (s.x / s.y).clamp(0.4, 3.0)
            }
            None if f.sc.settings.rotation % 2 == 1 => 2.0 / 3.0,
            None => 1.5,
        }
    }

    pub(super) fn cell_context_menu(
        ui: &mut egui::Ui,
        keys: &[String; 6],
        has_clip: bool,
        flag: Flag,
    ) -> Option<CellAction> {
        let mut chosen = None;
        let mut item = |ui: &mut egui::Ui, text: &str, key: &str, a, on| {
            let b = egui::Button::new(text).shortcut_text(RichText::new(key).color(theme::FAINT));
            if ui.add_enabled(on, b).clicked() {
                chosen = Some(a);
                ui.close();
            }
        };
        item(ui, "Open in editor", &keys[0], CellAction::Open, true);
        ui.separator();
        item(
            ui,
            "Pick",
            "P",
            CellAction::Flag(Flag::Pick),
            flag != Flag::Pick,
        );
        item(
            ui,
            "Reject",
            "X",
            CellAction::Flag(Flag::Reject),
            flag != Flag::Reject,
        );
        item(
            ui,
            "Unflag",
            "U",
            CellAction::Flag(Flag::None),
            flag != Flag::None,
        );
        ui.separator();
        item(ui, "Convert…", "", CellAction::Convert, true);
        item(ui, "Export…", &keys[1], CellAction::Export, true);
        ui.separator();
        item(ui, "Detect frame", "", CellAction::DetectFrame, true);
        item(ui, "Rotate left", &keys[4], CellAction::Rotate(false), true);
        item(ui, "Rotate right", &keys[5], CellAction::Rotate(true), true);
        ui.separator();
        item(ui, "Copy settings", &keys[2], CellAction::Copy, true);
        item(ui, "Paste settings", &keys[3], CellAction::Paste, has_clip);
        ui.separator();
        item(ui, "Unconvert", "", CellAction::Unconvert, true);
        chosen
    }

    /// Box selection: drag from anywhere that isn't a button.
    pub(super) fn handle_marquee(
        &mut self,
        ui: &egui::Ui,
        content: Rect,
        bg: &egui::Response,
        marquee_hits: &[(usize, Rect)],
    ) {
        if bg.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let keep = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            let base = if keep {
                self.session.selected.clone()
            } else {
                BTreeSet::new()
            };
            self.grid.marquee = Some((p - content.min, base));
        }
        if let Some((start, base)) = &self.grid.marquee {
            if let Some(p) = ui.ctx().pointer_latest_pos() {
                let r = Rect::from_two_pos(content.min + *start, p);
                let mut sel = base.clone();
                sel.extend(
                    marquee_hits
                        .iter()
                        .filter(|(_, c)| c.intersects(r))
                        .map(|(i, _)| *i),
                );
                self.session.selected = sel;
                ui.painter().rect(
                    r,
                    2.0,
                    theme::ACCENT.gamma_multiply(0.12),
                    egui::Stroke::new(1.0, theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            if bg.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                self.grid.marquee = None;
            }
        }
    }

    pub(super) fn apply_grid_interactions(
        &mut self,
        bg_click: bool,
        clicked: Option<(usize, egui::Modifiers)>,
        double: Option<usize>,
        hover_action: Option<(usize, CellAction)>,
        ctx_action: Option<(usize, CellAction)>,
    ) {
        if bg_click && clicked.is_none() {
            self.session.selected.clear();
        }
        if let Some((i, m)) = clicked {
            let order: Vec<usize> = self.grid.cells.iter().map(|c| c.idx).collect();
            if m.shift {
                let a = self.session.anchor.unwrap_or(i);
                let pos = |x: usize| order.iter().position(|&o| o == x).unwrap_or(0);
                let (lo, hi) = (pos(a).min(pos(i)), pos(a).max(pos(i)));
                if !m.command {
                    self.session.selected.clear();
                }
                self.session.selected.extend(order[lo..=hi].iter().copied());
            } else if m.command {
                if !self.session.selected.remove(&i) {
                    self.session.selected.insert(i);
                }
                self.session.anchor = Some(i);
            } else {
                self.session.selected.clear();
                self.session.selected.insert(i);
                self.session.anchor = Some(i);
            }
            self.session.active = Some(i);
        }
        if let Some(i) = double {
            self.open_editor(i);
        }
        // Hover buttons act on that frame alone, or on the selection it is part of.
        if let Some((i, act)) = hover_action {
            let idx = if self.session.selected.contains(&i) {
                self.session.sel_vec()
            } else {
                vec![i]
            };
            if let CellAction::Flag(f) = act {
                self.dispatch(Action::SetFlag {
                    indices: idx,
                    flag: f,
                });
            }
        }
        if let Some((i, act)) = ctx_action {
            if !self.session.selected.contains(&i) {
                self.session.selected.clear();
                self.session.selected.insert(i);
            }
            self.session.active = Some(i);
            match act {
                CellAction::Open => self.open_editor(i),
                CellAction::Convert => self.dispatch(Action::OpenConvertFor {
                    targets: self.session.sel_vec(),
                }),
                CellAction::Export => self.dispatch(Action::OpenExportDialog {
                    targets: self.session.sel_vec(),
                }),
                CellAction::Copy => self.dispatch(Action::CopySettings),
                CellAction::Paste => self.dispatch(Action::PasteSettings),
                CellAction::Unconvert => self.dispatch(Action::Unconvert {
                    indices: self.session.sel_vec(),
                }),
                CellAction::DetectFrame => self.dispatch(Action::DetectFrames {
                    indices: self.session.sel_vec(),
                }),
                CellAction::Rotate(cw) => self.dispatch(Action::RotateFrames {
                    indices: self.session.sel_vec(),
                    clockwise: cw,
                }),
                CellAction::Flag(f) => self.dispatch(Action::SetFlag {
                    indices: self.session.sel_vec(),
                    flag: f,
                }),
            }
        }
    }
}

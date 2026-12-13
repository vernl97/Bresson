//! Keyboard navigation of the grid: arrows, Home/End and their Page
//! variants.

use eframe::egui::{self};

use super::NlpApp;

impl NlpApp {
    /// Arrow keys move the selection through the laid-out grid (up / down
    /// to the nearest frame of the next row); Shift extends it.
    pub fn grid_arrows(&mut self, ctx: &egui::Context) {
        let (key, shift) = ctx.input(|i| {
            let k = [
                egui::Key::ArrowLeft,
                egui::Key::ArrowRight,
                egui::Key::ArrowUp,
                egui::Key::ArrowDown,
            ]
            .into_iter()
            .find(|k| i.key_pressed(*k));
            (k, i.modifiers.shift)
        });
        let Some(key) = key else { return };
        if self.grid.cells.is_empty() {
            return;
        }
        let cells = &self.grid.cells;
        let cur = self
            .session
            .active
            .filter(|i| self.session.selected.contains(i))
            .or(self.session.selected.last().copied())
            .and_then(|i| cells.iter().position(|c| c.idx == i));
        let next = match cur {
            None => 0,
            Some(k) => {
                let c = cells[k];
                match key {
                    egui::Key::ArrowLeft => k.saturating_sub(1),
                    egui::Key::ArrowRight => (k + 1).min(cells.len() - 1),
                    _ => {
                        let row = if key == egui::Key::ArrowUp {
                            c.row.checked_sub(1)
                        } else {
                            Some(c.row + 1)
                        };
                        row.and_then(|r| {
                            cells
                                .iter()
                                .enumerate()
                                .filter(|(_, o)| o.row == r)
                                .min_by(|a, b| {
                                    (a.1.cx - c.cx).abs().total_cmp(&(b.1.cx - c.cx).abs())
                                })
                                .map(|(j, _)| j)
                        })
                        .unwrap_or(k)
                    }
                }
            }
        };
        let next = cells[next].idx;
        if shift {
            let a = self.session.anchor.unwrap_or(next);
            let (pa, pn) = (
                cells.iter().position(|c| c.idx == a).unwrap_or(0),
                cells.iter().position(|c| c.idx == next).unwrap_or(0),
            );
            self.session.selected = cells[pa.min(pn)..=pa.max(pn)]
                .iter()
                .map(|c| c.idx)
                .collect();
        } else {
            self.session.selected.clear();
            self.session.selected.insert(next);
            self.session.anchor = Some(next);
        }
        self.session.active = Some(next);
        self.grid.scroll_to = Some(next);
    }
}

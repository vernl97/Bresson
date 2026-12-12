//! The roll's thumbnail grid: uniform cells like Lightroom's, each with its
//! picture centred in its own shape, frame numbers, pick / reject marks,
//! filters, box selection, hover actions, negatives on demand and a quick look. Also the strip of actions for the selection.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, Rect, RichText, Sense, pos2, vec2};

use super::widgets::{self, theme};
use super::{NlpApp, ProxyState, to_color_image};
use crate::engine::settings::*;
use crate::engine::sidecar::Flag;

mod flags;
mod interact;
mod nav;
mod paint;

use flags::hover_buttons;
pub(super) use flags::paint_flag;
use paint::CellPaintCtx;

/// Which frames the grid shows.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum GridFilter {
    #[default]
    All,
    Picks,
    /// Frames still to decide on.
    Unflagged,
    Rejected,
}

/// One laid-out cell, for keyboard navigation: frame, row and centre x.
#[derive(Clone, Copy)]
struct Cell {
    idx: usize,
    row: usize,
    cx: f32,
}

#[derive(Default)]
pub struct GridState {
    pub filter: GridFilter,
    pub quick_look: bool,
    /// Show the scanned negatives instead of the conversions (also while N is held).
    pub negatives: bool,
    /// The quick look render: frame path, the settings it shows, texture.
    pub(super) ql: Option<(PathBuf, Settings, egui::TextureHandle)>,
    /// Box selection in progress: start (content coordinates) and the
    /// selection it adds to.
    marquee: Option<(egui::Vec2, BTreeSet<usize>)>,
    /// The last layout, in display order.
    cells: Vec<Cell>,
    /// Frame to scroll into view on the next paint.
    scroll_to: Option<usize>,
}

impl GridState {
    /// Another roll opened: what pointed at the old frames goes, and the
    /// filter returns to All (the new roll may have no picks or rejects).
    /// Showing negatives is a view choice and stays.
    pub fn reset_for_roll(&mut self) {
        *self = Self {
            negatives: self.negatives,
            ..Default::default()
        };
    }
}

#[derive(Clone, Copy)]
pub(super) enum CellAction {
    Open,
    Convert,
    Export,
    Copy,
    Paste,
    Unconvert,
    DetectFrame,
    Rotate(bool),
    Flag(Flag),
}

/// egui memory key: the frame indices the grid painted last, for
/// visible-first loading.
pub const GRID_VISIBLE: &str = "grid_visible";

/// Gutter between tiles, and between the tiles and the grid's edge.
pub(super) const GAP: f32 = 8.0;
pub(super) const MARGIN: f32 = 12.0;
pub(super) const TILE_RADIUS: f32 = 4.0;
/// Header strip of a tile: frame number, flags, status, the name while hovered.
pub(super) const HEADER_H: f32 = 26.0;
/// Space around the picture, on the sides and below it.
pub(super) const PICTURE_PAD: f32 = 8.0;
/// Room for the frame number, so the flags line up from tile to tile.
pub(super) const NUMBER_W: f32 = 24.0;
/// The pick and reject icons in the header,
pub(super) const FLAG_SIZE: f32 = 18.0;
/// and their click targets, wide enough to keep the two opposite actions apart.
pub(super) const FLAG_TARGET: f32 = 24.0;
/// Header text: the frame number and the name.
pub(super) const HEADER_TEXT: f32 = 11.0;
impl NlpApp {
    /// Whether the grid should show negatives this frame.
    pub fn negatives_shown(&self, ctx: &egui::Context) -> bool {
        self.grid.negatives
            || (!ctx.egui_wants_keyboard_input()
                && !self.grid.quick_look
                && ctx.input(|i| i.key_down(egui::Key::N) && !i.modifiers.any()))
    }

    /// Frames the grid shows under the current filter, in roll order.
    pub fn shown_frames(&self) -> Vec<usize> {
        (0..self.frames.len())
            .filter(|&i| match self.grid.filter {
                GridFilter::All => true,
                GridFilter::Picks => self.frames[i].sc.flag == Flag::Pick,
                GridFilter::Unflagged => self.frames[i].sc.flag == Flag::None,
                GridFilter::Rejected => self.frames[i].sc.flag == Flag::Reject,
            })
            .collect()
    }

    /// Picks, unflagged and rejected frames, for the filter tabs.
    pub fn filter_counts(&self) -> (usize, usize, usize) {
        let count = |flag| self.frames.iter().filter(|f| f.sc.flag == flag).count();
        (count(Flag::Pick), count(Flag::None), count(Flag::Reject))
    }

    /// The frames Export and the contact sheet act on: the selection, or else
    /// the frames on show without the rejected ones.
    pub fn export_scope(&self) -> Vec<usize> {
        if !self.selected.is_empty() {
            return self.sel_vec();
        }
        self.shown_frames()
            .into_iter()
            .filter(|&i| self.frames[i].sc.flag != Flag::Reject)
            .collect()
    }

    /// Rejected frames on show that [`Self::export_scope`] leaves out.
    pub fn rejects_skipped(&self) -> usize {
        if !self.selected.is_empty() {
            return 0;
        }
        self.shown_frames()
            .into_iter()
            .filter(|&i| self.frames[i].sc.flag == Flag::Reject)
            .count()
    }

    /// The Export button's label. "All" is only said when it is true.
    pub fn export_label(&self) -> String {
        let n = self.export_scope().len();
        if self.selected.is_empty() {
            match self.grid.filter {
                GridFilter::All if self.rejects_skipped() == 0 => return "Export all".into(),
                GridFilter::Picks => return "Export picks".into(),
                _ => {}
            }
        }
        if n == 0 {
            return "Export".into();
        }
        format!("Export {n}")
    }

    pub fn grid(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let cmd = egui::Modifiers::COMMAND;
        let none = egui::Modifiers::NONE;
        let key = |m, k| widgets::shortcut(&ctx, m, k);
        let keys = [
            key(none, egui::Key::Enter),
            key(cmd, egui::Key::E),
            key(cmd, egui::Key::C),
            key(cmd, egui::Key::V),
            key(cmd, egui::Key::OpenBracket),
            key(cmd, egui::Key::CloseBracket),
        ];
        let negatives = self.negatives_shown(&ctx);
        let shown = self.shown_frames();
        // Frames the filter hides drop out of the selection, so actions
        // never reach frames you can't see.
        self.selected.retain(|i| shown.contains(i));
        if shown.is_empty() {
            self.empty_filter_ui(ui);
            return;
        }
        let now = ui.input(|i| i.time);
        // Pinch or Ctrl/Cmd + scroll over the grid resizes the thumbnails,
        // like the slider in the status strip.
        if ui.rect_contains_pointer(ui.max_rect()) {
            let z = ui.input(|i| i.zoom_delta());
            if z != 1.0 {
                self.thumb_size = (self.thumb_size * z).clamp(110.0, 340.0);
            }
        }
        let mut clicked: Option<(usize, egui::Modifiers)> = None;
        let mut double: Option<usize> = None;
        let mut ctx_action: Option<(usize, CellAction)> = None;
        let mut hover_action: Option<(usize, CellAction)> = None;
        let mut bg_click = false;
        let roll_frames = self.frames.iter().filter(|f| f.is_roll()).count();
        let paint_ctx = CellPaintCtx {
            negatives,
            roll_frames,
            now,
        };
        let scroll_to = self.grid.scroll_to.take();
        let mut cells: Vec<Cell> = Vec::new();
        let mut visible: Vec<usize> = Vec::new();
        let mut marquee_hits: Vec<(usize, Rect)> = Vec::new();
        // A quiet scrollbar, and a row cut off by the bar below fades out
        // rather than ending in what reads as empty tiles.
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.foreground_color = false;
        scroll.fade.strength = 1.0;
        scroll.fade.size = 36.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let w = ui.available_width();
                let inner = w - 2.0 * MARGIN;
                // Uniform tiles, as many columns as fit; the picture sits
                // centred in its tile with its own shape.
                let cols = (((inner + GAP) / (self.thumb_size + GAP)).floor() as usize).max(1);
                let cell_w = (inner - GAP * (cols - 1) as f32) / cols as f32;
                // The picture's square, plus the header and padding around it.
                let cell_h = cell_w - 2.0 * PICTURE_PAD + HEADER_H + PICTURE_PAD;
                let nrows = shown.len().div_ceil(cols);
                let height = nrows as f32 * (cell_h + GAP) - GAP + 2.0 * MARGIN;
                let (content, bg) = ui.allocate_exact_size(
                    vec2(w, height.max(ui.available_height())),
                    Sense::click_and_drag(),
                );
                ui.painter().rect_filled(content, 0.0, theme::BG);

                for (r, items) in shown.chunks(cols).enumerate() {
                    let y = content.top() + MARGIN + r as f32 * (cell_h + GAP);
                    for (c, &i) in items.iter().enumerate() {
                        let x = content.left() + MARGIN + c as f32 * (cell_w + GAP);
                        let cell = Rect::from_min_size(pos2(x, y), vec2(cell_w, cell_h));
                        let area = Rect::from_min_max(
                            cell.min + vec2(PICTURE_PAD, HEADER_H),
                            cell.max - vec2(PICTURE_PAD, PICTURE_PAD),
                        );
                        let a = self.cell_aspect(i, negatives);
                        let fit = vec2(
                            area.width().min(area.height() * a),
                            area.height().min(area.width() / a),
                        );
                        let img = Rect::from_center_size(area.center(), fit);
                        cells.push(Cell {
                            idx: i,
                            row: r,
                            cx: cell.center().x,
                        });
                        marquee_hits.push((i, cell));
                        if scroll_to == Some(i) {
                            ui.scroll_to_rect(cell.expand(GAP), None);
                        }
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        visible.push(i);
                        let resp = ui.interact(cell, ui.id().with(("cell", i)), Sense::click());
                        self.paint_cell(ui, i, img, cell, &resp, &paint_ctx);
                        // Pick and reject in the header while hovered.
                        if (resp.hovered() || ui.rect_contains_pointer(cell))
                            && let Some(a) = hover_buttons(ui, i, cell, self.frames[i].sc.flag)
                        {
                            hover_action = Some((i, a));
                        }
                        if resp.double_clicked() {
                            double = Some(i);
                        } else if resp.clicked() {
                            clicked = Some((i, ui.input(|inp| inp.modifiers)));
                        }
                        let has_clip = self.clipboard.is_some();
                        let flag = self.frames[i].sc.flag;
                        resp.context_menu(|ui| {
                            if let Some(act) = Self::cell_context_menu(ui, &keys, has_clip, flag) {
                                ctx_action = Some((i, act));
                            }
                        });
                    }
                }

                self.handle_marquee(ui, content, &bg, &marquee_hits);
                if bg.clicked() {
                    bg_click = true;
                }
            });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(GRID_VISIBLE), visible));
        self.grid.cells = cells;
        self.apply_grid_interactions(bg_click, clicked, double, hover_action, ctx_action);
    }

    fn empty_filter_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space((ui.available_height() * 0.35).max(24.0));
        ui.vertical_centered(|ui| {
            let (title, hint) = match self.grid.filter {
                GridFilter::Unflagged => (
                    "Every frame is flagged",
                    "Picks and rejects have their own tabs.",
                ),
                GridFilter::Rejected => ("No rejected frames", "Press X on a frame to reject it."),
                _ => ("No picks yet", "Press P on a frame to pick it."),
            };
            ui.label(RichText::new(title).font(theme::medium(16.0)));
            ui.label(RichText::new(hint).color(theme::MUTED));
            ui.add_space(8.0);
            if ui.add(widgets::ghost("Show all frames")).clicked() {
                self.grid.filter = GridFilter::All;
            }
        });
    }
}

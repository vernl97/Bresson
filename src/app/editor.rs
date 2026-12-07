//! Editor View: fine-tune one frame. Layout: a light toolbar (navigation,
//! zoom, history on the left; title centred; geometry and export on the
//! right), a grey canvas with zoom / pan and an interactive crop mode, and a
//! sidebar holding the plugin's Convert / Edit / Advanced controls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, RichText, Sense, vec2};

use super::widgets::{self, Icon, icon_button, icon_button_tinted, theme};
use super::{NlpApp, ProxyState, View};
use crate::engine::decode::SourceImage;
use crate::engine::settings::*;
use crate::engine::sidecar::Flag;

mod burn;
mod canvas;
mod crop;
mod heal;
mod preview;
mod sidebar;

use burn::BurnEdit;
#[cfg(test)]
pub(crate) use burn::BurnMode;
use canvas::{ZoomAnim, ZoomReq};
pub(super) use crop::rotate_insets;
use crop::{CropEdit, CropGrid};
use heal::HealEdit;
use preview::PreviewCache;
use sidebar::Section;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ColorTab {
    Mids,
    Highs,
    Shadows,
}

/// What the histogram panel shows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum HistView {
    #[default]
    Histogram,
    Curves,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    WhiteBalance,
    FilmBase,
}

pub struct Editor {
    pub path: Option<PathBuf>,
    /// The decoded preview of `path`: loading, ready, or why it couldn't be
    /// decoded (opening the frame again retries).
    pub image: ProxyState,
    pub(super) preview: PreviewCache,
    pub before: bool,
    color_tab: ColorTab,
    hist_view: HistView,
    pub(super) film_open: bool,
    /// Counts the photos opened in this session: the sidebar's section ids
    /// include it, so each photo starts with its default sections.
    epoch: u32,
    /// The tool that has the canvas (see [`Tool`]).
    tool: Tool,
    committed: Option<Settings>,
    /// Display scale (screen points per preview pixel); `None` = fit.
    zoom: Option<f32>,
    pan: egui::Vec2,
    crop_grid: CropGrid,
    /// The Finishing section, across frames (section states reset per frame).
    finishing_open: bool,
    zoom_req: Option<ZoomReq>,
    /// The frame edited last and its settings, and the edit before that on a
    /// different frame (what "Previous" applies). Kept across frames.
    last_edit: Option<(PathBuf, Settings)>,
    prev_edit: Option<Settings>,
    zoom_anim: Option<ZoomAnim>,
    /// Paint clipped highlights red and blocked shadows blue (J).
    pub clip_view: bool,
    /// Info overlay at the canvas's top left (I).
    pub info: bool,
    /// Before/after split view (⇧B), the divider at `split_pos` (0..1).
    pub split: bool,
    split_pos: f32,
    /// The thumbnail strip under the canvas (F).
    pub filmstrip: bool,
}

/// The tool that has the canvas. The eyedropper, crop, heal and dodge & burn
/// each take over the canvas, so one is on at a time.
#[derive(Clone, Default)]
pub(in crate::app) enum Tool {
    #[default]
    None,
    Pick(Pick),
    /// Crop & straighten, its edit pending until Close, Done or Enter.
    Crop(CropEdit),
    /// Spot healing; it stays on from frame to frame.
    Heal(HealEdit),
    /// The dodge & burn brush; it stays on from frame to frame.
    Burn(BurnEdit),
}

impl Editor {
    /// Test hook: adjust the pending crop.
    #[cfg(test)]
    pub fn set_pending_crop(&mut self, insets: [f32; 4], angle: f32) {
        if let Some(c) = self.crop_mut() {
            c.insets = insets;
            c.angle = angle;
            self.preview.dirty = true;
        }
    }

    /// The decoded preview, once it has arrived.
    pub fn src(&self) -> Option<&Arc<SourceImage>> {
        match &self.image {
            ProxyState::Ready(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.image, ProxyState::Loading)
    }

    pub fn load_error(&self) -> Option<&str> {
        match &self.image {
            ProxyState::Failed(e) => Some(e),
            _ => None,
        }
    }

    pub(in crate::app) fn pick(&self) -> Option<Pick> {
        match self.tool {
            Tool::Pick(p) => Some(p),
            _ => None,
        }
    }

    pub(in crate::app) fn crop(&self) -> Option<&CropEdit> {
        match &self.tool {
            Tool::Crop(c) => Some(c),
            _ => None,
        }
    }

    pub(in crate::app) fn crop_mut(&mut self) -> Option<&mut CropEdit> {
        match &mut self.tool {
            Tool::Crop(c) => Some(c),
            _ => None,
        }
    }

    pub(in crate::app) fn heal(&self) -> Option<&HealEdit> {
        match &self.tool {
            Tool::Heal(h) => Some(h),
            _ => None,
        }
    }

    pub(in crate::app) fn heal_mut(&mut self) -> Option<&mut HealEdit> {
        match &mut self.tool {
            Tool::Heal(h) => Some(h),
            _ => None,
        }
    }

    pub(in crate::app) fn burn(&self) -> Option<&BurnEdit> {
        match &self.tool {
            Tool::Burn(b) => Some(b),
            _ => None,
        }
    }

    pub(in crate::app) fn burn_mut(&mut self) -> Option<&mut BurnEdit> {
        match &mut self.tool {
            Tool::Burn(b) => Some(b),
            _ => None,
        }
    }

    /// Switch tools. Leaving dodge & burn redraws the preview, which showed
    /// its stroke in progress.
    pub(in crate::app) fn set_tool(&mut self, tool: Tool) {
        if matches!(self.tool, Tool::Burn(_)) {
            self.preview.dirty = true;
        }
        self.tool = tool;
    }

    /// Close whatever tool is on.
    pub(in crate::app) fn close_tool(&mut self) {
        self.set_tool(Tool::None);
    }

    /// Store a tool's state back after its panel, bar or overlay worked on a
    /// copy; `open == false` closes it. Nothing happens if that UI switched to
    /// another tool meanwhile, so it can't bring the old one back.
    pub(in crate::app) fn put_back(&mut self, tool: Tool, open: bool) {
        if std::mem::discriminant(&self.tool) != std::mem::discriminant(&tool) {
            return;
        }
        if open {
            self.tool = tool;
        } else {
            self.close_tool();
        }
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            path: None,
            image: ProxyState::NotLoaded,
            preview: PreviewCache::default(),
            before: false,
            color_tab: ColorTab::Mids,
            hist_view: HistView::default(),
            film_open: false,
            epoch: 0,
            tool: Tool::None,
            committed: None,
            zoom: None,
            pan: egui::Vec2::ZERO,
            crop_grid: CropGrid::default(),
            finishing_open: false,
            zoom_req: None,
            last_edit: None,
            prev_edit: None,
            zoom_anim: None,
            clip_view: false,
            info: false,
            split: false,
            split_pos: 0.5,
            filmstrip: true,
        }
    }
}

impl Editor {
    #[cfg(test)]
    pub fn is_zoomed(&self) -> bool {
        self.zoom.is_some()
    }

    /// Test hook: what a double-click at `pos` requests.
    #[cfg(test)]
    pub fn double_click_at(&mut self, pos: egui::Pos2) {
        self.zoom_req = Some(ZoomReq::Toggle(pos));
    }

    pub fn load(&mut self, path: &Path, settings: Settings) {
        let (keep, view, strip, epoch) = (
            self.color_tab,
            self.hist_view,
            self.filmstrip,
            self.epoch + 1,
        );
        let edits = (self.last_edit.take(), self.prev_edit.take());
        // Heal and dodge & burn stay on; the eyedropper and a pending crop
        // belong to the frame left.
        let tool = match std::mem::take(&mut self.tool) {
            Tool::Heal(h) => Tool::Heal(h.for_next_frame()),
            Tool::Burn(b) => Tool::Burn(b.for_next_frame()),
            _ => Tool::None,
        };
        let crop_grid = self.crop_grid;
        *self = Editor {
            last_edit: edits.0,
            prev_edit: edits.1,
            path: Some(path.to_path_buf()),
            image: ProxyState::Loading,
            committed: Some(settings),
            epoch,
            tool,
            crop_grid,
            ..Default::default()
        };
        self.color_tab = keep;
        self.hist_view = view;
        self.filmstrip = strip;
    }

    /// The largest and smallest stop of the shown negative's dodge & burn map.
    #[cfg(test)]
    pub(crate) fn local_range(&self) -> Option<(f32, f32)> {
        let m = self.preview.neg.as_ref()?.local.as_ref()?;
        Some(
            m.iter()
                .fold((f32::MIN, f32::MAX), |(hi, lo), &v| (hi.max(v), lo.min(v))),
        )
    }

    /// The settings an undo step brought back: the base for the next one.
    pub fn set_committed(&mut self, s: Settings) {
        self.committed = Some(s);
        self.invalidate();
    }

    /// Force the negative to be re-prepared and the preview re-rendered.
    pub fn invalidate(&mut self) {
        self.preview.invalidate();
    }
}

/// Starting height of the editor's filmstrip; the user drags its top edge to resize it.
const FILMSTRIP_H: f32 = 104.0;
/// Smallest and largest filmstrip heights the drag handle allows.
const FILMSTRIP_H_RANGE: std::ops::RangeInclusive<f32> = 48.0..=320.0;
/// Height of the bar under the canvas.
const VIEW_BAR_H: f32 = 36.0;

impl NlpApp {
    fn editor_index(&self) -> Option<usize> {
        let p = self.editor.path.as_ref()?;
        self.index_of(p)
    }

    /// Commit a settings change made in the editor.
    fn apply_change(&mut self, i: usize, before: &Settings, s: Settings) {
        if s == *before {
            return;
        }
        let wb_changed = s.wb_mode != before.wb_mode;
        self.frames[i].sc.settings = s;
        if wb_changed {
            self.frames[i].apply_wb_mode();
        }
        self.mark_changed(i);
        self.editor.preview.dirty = true;
        let path = &self.frames[i].path;
        if let Some((p, last)) = self.editor.last_edit.take()
            && p != *path
        {
            self.editor.prev_edit = Some(last);
        }
        self.editor.last_edit = Some((path.clone(), self.frames[i].sc.settings.clone()));
    }

    fn track_history(&mut self, i: usize, pointer_down: bool) {
        if pointer_down {
            return;
        }
        let cur = &self.frames[i].sc.settings;
        match &self.editor.committed {
            Some(c) if c != cur => {
                let step = vec![(self.frames[i].path.clone(), c.clone())];
                self.editor.committed = Some(cur.clone());
                self.history.push(step);
            }
            None => self.editor.committed = Some(cur.clone()),
            _ => {}
        }
    }

    /// Start or stop an eyedropper. The eyedropper, crop and heal each take
    /// over the canvas, so one is on at a time: picking closes heal, and
    /// waits for the crop to close.
    pub(super) fn set_pick(&mut self, pick: Option<Pick>) {
        match pick {
            Some(_) if self.editor.crop().is_some() => {}
            Some(p) => self.editor.set_tool(Tool::Pick(p)),
            None if self.editor.pick().is_some() => self.editor.close_tool(),
            None => {}
        }
    }

    fn leave_editor(&mut self) {
        if let Some(i) = self.editor_index() {
            self.save_frame(i);
        }
        self.editor.close_tool();
        self.view = View::Folder;
        if self.single_mode {
            // Lone image: return to the welcome screen.
            self.save_all();
            self.frames.clear();
            self.selected.clear();
            self.active = None;
            self.single_mode = false;
            self.editor = super::editor::Editor::default();
        }
    }

    /// Previous / next frame, wrapping around, through every frame in the
    /// folder (converted or not).
    fn goto(&mut self, i: usize, delta: isize) {
        let n = self.frames.len() as isize;
        if n < 2 {
            return;
        }
        let j = (i as isize + delta.signum()).rem_euclid(n);
        self.save_frame(i);
        self.selected.clear();
        self.selected.insert(j as usize);
        self.open_editor(j as usize);
    }

    /// The frame as converted, before any slider edit: every adjustment
    /// section back at its default, geometry and source kept. What
    /// Before and Split compare against.
    fn baseline_settings(&self, i: usize, s: &Settings) -> Settings {
        let mut reference = s.clone();
        self.reset_edits(i, &mut reference);
        let mut b = s.clone();
        for sec in [
            Section::Tone,
            Section::WhiteBalance,
            Section::PrintCharacter,
            Section::Colour,
        ] {
            sec.reset(&mut b, &reference);
        }
        b
    }

    /// Settings the preview renders with (crop mode shows the uncropped,
    /// live-straightened frame).
    fn preview_settings(&self, i: usize) -> Settings {
        let mut s = self.frames[i].sc.settings.clone();
        if let Some(stroke) = self.editor.burn().and_then(|b| b.pending()) {
            s.burn.push(stroke.clone());
        }
        if let Some(c) = self.editor.crop() {
            s.crop = [0.0; 4];
            s.straighten = c.angle;
            s.rotation = c.rotation;
            s.flip_h = c.flip_h;
        }
        s
    }

    pub fn editor_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(i) = self.editor_index() else {
            self.view = View::Folder;
            return;
        };
        let pointer_down = ctx.input(|inp| inp.pointer.any_down());
        if self.editor_shortcuts(&ctx, i) {
            return;
        }
        self.track_history(i, pointer_down);
        self.update_preview(&ctx, i, pointer_down);
        if self.editor.preview.dirty {
            ctx.request_repaint();
        }

        let before = self.frames[i].sc.settings.clone();
        let mut s = before.clone();

        egui::Panel::top("editor_toolbar")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| self.toolbar(ui, i, &mut s));

        // The toolbar may have left the editor (back) or switched frames.
        if self.view != View::Editor || self.editor_index() != Some(i) {
            return;
        }
        // Laid out before the sidebar so it spans the full window width and the
        // sidebar sits on top of it instead of running down beside it.
        if self.editor.filmstrip && self.frames.len() > 1 {
            // Resizable from its top edge; egui keeps the chosen height for this panel id.
            egui::Panel::bottom("editor_filmstrip")
                .resizable(true)
                .default_size(FILMSTRIP_H)
                .size_range(FILMSTRIP_H_RANGE)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG)
                        .inner_margin(egui::Margin::symmetric(0, 2)),
                )
                .show(ui, |ui| self.filmstrip(ui, i));
            if self.editor_index() != Some(i) {
                return;
            }
        }

        // Also before the sidebar, so the bar runs as far as the filmstrip. Crop &
        // straighten swaps the bar's contents, never its place, so the picture stays put.
        egui::Panel::bottom("editor_view_bar")
            .exact_size(VIEW_BAR_H)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| {
                if self.editor.crop().is_some() {
                    self.crop_bar(ui, i);
                } else if self.editor.heal().is_some() {
                    self.heal_bar(ui);
                } else if self.editor.burn().is_some() {
                    self.burn_bar(ui);
                } else {
                    self.view_bar(ui, i);
                }
            });
        // The view bar may have moved to another frame.
        if self.view != View::Editor || self.editor_index() != Some(i) {
            return;
        }

        egui::Panel::right("editor_sidebar")
            .resizable(true)
            .default_size(340.0)
            .min_size(300.0)
            .max_size(480.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 6,
                        top: 0,
                        bottom: 8,
                    }),
            )
            .show(ui, |ui| self.sidebar(ui, i, &mut s));

        if self.editor_index() == Some(i) && self.editor.crop().is_none() {
            self.apply_change(i, &before, s);
        } else if self.editor_index() == Some(i) {
            // In crop mode only geometry-independent edits apply directly.
            let mut s2 = s;
            s2.crop = before.crop;
            s2.straighten = before.straighten;
            self.apply_change(i, &before, s2);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::CANVAS))
            .show(ui, |ui| {
                self.canvas(ui, i);
                self.info_overlay(ui, i);
            });
    }

    /// Display scale of 100 % relative to the preview's own size.
    fn full_scale(&self) -> f32 {
        self.editor
            .src()
            .map(|s| {
                s.info.full_width.max(s.info.full_height) as f32 / s.width.max(s.height) as f32
            })
            .unwrap_or(1.0)
    }

    /// The strip under the canvas: compare and flags on the left, zoom on the
    /// right. The frame counter lives in the top bar; arrow keys and the
    /// filmstrip cover navigation.
    fn view_bar(&mut self, ui: &mut egui::Ui, i: usize) {
        #[derive(Clone, Copy, PartialEq)]
        enum Preset {
            Fit,
            One,
            Other,
        }
        let full = self.full_scale();
        let preset = match self.editor.zoom {
            None => Preset::Fit,
            Some(z) if (z / full - 1.0).abs() < 0.01 => Preset::One,
            Some(_) => Preset::Other,
        };
        ui.horizontal_centered(|ui| {
            let toggle = |ui: &mut egui::Ui, label: &str, on: bool, tip: &str| {
                let g = ui.painter().layout_no_wrap(
                    label.to_string(),
                    theme::medium(11.5),
                    theme::TEXT,
                );
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(g.size().x + 16.0, 28.0), egui::Sense::click());
                if on {
                    ui.painter().rect_filled(rect, 5.0, theme::HOVER);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 5.0, theme::SURFACE);
                }
                let col = if on || resp.hovered() {
                    theme::TEXT
                } else {
                    theme::MUTED
                };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    theme::medium(11.5),
                    col,
                );
                resp.on_hover_text(tip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            };
            ui.spacing_mut().item_spacing.x = 2.0;
            let ib = |ui: &mut egui::Ui, icon: Icon, tip: &str, on: bool| {
                icon_button(ui, icon, tip, on, true).clicked()
            };
            // A thin vertical rule between groups of buttons.
            let divider = |ui: &mut egui::Ui| {
                ui.add_space(6.0);
                let (rect, _) = ui.allocate_exact_size(vec2(1.0, 16.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, theme::TRACK);
                ui.add_space(6.0);
            };
            if ib(
                ui,
                Icon::Before,
                "Before: the photo without slider edits (B)",
                self.editor.before,
            ) {
                self.editor.before = !self.editor.before;
                self.editor.split = false;
                self.editor.preview.dirty = true;
            }
            if ib(
                ui,
                Icon::Split,
                "Before | after side by side (Shift+B)",
                self.editor.split,
            ) {
                self.editor.split = !self.editor.split;
                self.editor.before = false;
                self.editor.preview.dirty = true;
            }
            divider(ui);
            // Flags: a click sets, a second click clears (P / X / U).
            let flag = self.frames[i].sc.flag;
            for (f, icon, tip) in [
                (Flag::Pick, Icon::Flag, "Pick (P)"),
                (Flag::Reject, Icon::Reject, "Reject (X)"),
            ] {
                let on = flag == f;
                let tint = match f {
                    Flag::Pick => theme::OK,
                    _ => theme::ERR,
                };
                if icon_button_tinted(ui, icon, tip, on, true, on.then_some(tint)).clicked() {
                    self.set_flag(&[i], if on { Flag::None } else { f });
                }
            }
            divider(ui);
            // Quarter turns, applied at once. Inside Crop & straighten they are pending.
            let cmd = egui::Modifiers::COMMAND;
            let key = |k| widgets::shortcut(ui.ctx(), cmd, k);
            let left = format!("Rotate left ({})", key(egui::Key::OpenBracket));
            let right = format!("Rotate right ({})", key(egui::Key::CloseBracket));
            if ib(ui, Icon::RotateLeft, &left, false) {
                self.rotate_frames(&[i], false);
            }
            if ib(ui, Icon::RotateRight, &right, false) {
                self.rotate_frames(&[i], true);
            }
            // Zoom presets in the same button style, right-aligned (laid out
            // right to left, so listed from the last).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let presets = [
                    (Preset::One, "100%", "Zoom to 100 %"),
                    (Preset::Fit, "Fit", "Fit the whole picture"),
                ];
                for (pr, label, tip) in presets {
                    if toggle(ui, label, preset == pr, tip) {
                        self.editor.zoom_req = Some(match pr {
                            Preset::Fit | Preset::Other => ZoomReq::Absolute(0.0),
                            Preset::One => ZoomReq::Absolute(full),
                        });
                    }
                }
                // The level itself, left of the presets so they stay put.
                if preset == Preset::Other
                    && let Some(z) = self.editor.zoom
                {
                    let level = format!("{:.0}%", z / full * 100.0);
                    toggle(ui, &level, true, "Current zoom");
                }
            });
        });
    }

    /// Thumbnails of every frame; a click opens that frame.
    fn filmstrip(&mut self, ui: &mut egui::Ui, i: usize) {
        // The panel's inner height: the thumbnails fill whatever the drag leaves.
        let h = ui.available_height();
        let mut open = None;
        let scroll_id = ui.id().with("filmstrip_scrolled_to");
        let scrolled_to: Option<usize> = ui.data(|d| d.get_temp(scroll_id));
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    // Square cells like Lightroom's filmstrip: number and flag on
                    // top, the picture centred in its own shape.
                    for (j, f) in self.frames.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(h, h), egui::Sense::click());
                        if j == i && scrolled_to != Some(i) {
                            resp.scroll_to_me(Some(egui::Align::Center));
                        }
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let p = ui.painter();
                        let fill = if j == i {
                            egui::Color32::from_rgb(78, 78, 84)
                        } else if resp.hovered() {
                            theme::HOVER
                        } else {
                            theme::SURFACE
                        };
                        p.rect_filled(rect, 0.0, fill);
                        let head = (h * 0.2).clamp(12.0, 18.0);
                        // Symmetric padding keeps the picture vertically centred in the cell.
                        let area = rect.shrink2(vec2(6.0, head));
                        if let Some(t) = &f.thumb {
                            let a = t.size_vec2().x / t.size_vec2().y;
                            let fit = vec2(
                                area.width().min(area.height() * a),
                                area.height().min(area.width() / a),
                            );
                            let img = egui::Rect::from_center_size(area.center(), fit);
                            p.rect_filled(
                                img.translate(vec2(1.0, 1.0)),
                                0.0,
                                egui::Color32::from_black_alpha(70),
                            );
                            egui::Image::new((t.id(), t.size_vec2())).paint_at(ui, img);
                            ui.painter().rect_stroke(
                                img,
                                0.0,
                                egui::Stroke::new(1.0, egui::Color32::BLACK),
                                egui::StrokeKind::Outside,
                            );
                        }
                        let p = ui.painter();
                        let num = p.layout_no_wrap(
                            format!("{}", j + 1),
                            theme::medium(11.0),
                            if j == i { theme::TEXT } else { theme::MUTED },
                        );
                        let nw = num.size().x;
                        p.galley(
                            rect.min + vec2(6.0, (head - num.size().y) / 2.0 + 1.0),
                            num,
                            theme::MUTED,
                        );
                        let mark = egui::Rect::from_min_size(
                            rect.min + vec2(6.0 + nw + 4.0, (head - 11.0) / 2.0 + 1.0),
                            vec2(11.0, 11.0),
                        );
                        match f.sc.flag {
                            Flag::Pick => super::grid::paint_flag(p, mark, theme::OK, true),
                            Flag::Reject => {
                                widgets::paint_icon(p, mark, widgets::Icon::Reject, theme::ERR)
                            }
                            Flag::None => {}
                        }
                        if j == i {
                            ui.painter().rect_stroke(
                                rect,
                                0.0,
                                egui::Stroke::new(2.0, theme::ACCENT),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if resp.on_hover_text(&f.name).clicked() && j != i {
                            open = Some(j);
                        }
                    }
                });
            });
        ui.data_mut(|d| d.insert_temp(scroll_id, i));
        if let Some(j) = open {
            self.save_frame(i);
            self.selected.clear();
            self.selected.insert(j);
            self.open_editor(j);
        }
    }

    /// Returns true when the view changed and drawing should stop.
    fn editor_shortcuts(&mut self, ctx: &egui::Context, i: usize) -> bool {
        if ctx.egui_wants_keyboard_input() || self.modal_open() {
            return false;
        }
        self.handle_edit_shortcuts(ctx, i);
        self.handle_view_shortcuts(ctx, i);
        self.handle_tool_shortcuts(ctx, i)
    }

    fn handle_edit_shortcuts(&mut self, ctx: &egui::Context, i: usize) {
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let (undo, redo, copy, paste, sync, rot_left, rot_right, flip, export) = ctx.input(|inp| {
            let cmd = inp.modifiers.command;
            let shift = inp.modifiers.shift;
            (
                cmd && !shift && inp.key_pressed(egui::Key::Z),
                (cmd && shift && inp.key_pressed(egui::Key::Z))
                    || (cmd && !mac && inp.key_pressed(egui::Key::Y)),
                cmd && inp.key_pressed(egui::Key::C),
                cmd && !shift && inp.key_pressed(egui::Key::V),
                cmd && shift && inp.key_pressed(egui::Key::V),
                cmd && inp.key_pressed(egui::Key::OpenBracket),
                cmd && inp.key_pressed(egui::Key::CloseBracket),
                !cmd && inp.key_pressed(egui::Key::H),
                cmd && !shift && inp.key_pressed(egui::Key::E),
            )
        });
        if copy {
            self.copy_settings();
        }
        if paste {
            self.paste_settings_to(vec![i]);
        }
        if sync {
            self.paste_settings_to((0..self.frames.len()).collect());
        }
        if (rot_left || rot_right || flip) && self.editor.crop().is_some() {
            self.crop_transform(if flip { None } else { Some(rot_right) });
        } else if rot_left || rot_right || flip {
            let s = &mut self.frames[i].sc.settings;
            if flip {
                s.flip_h = !s.flip_h;
                s.crop = [s.crop[2], s.crop[1], s.crop[0], s.crop[3]];
            } else if rot_right {
                s.rotation = (s.rotation + 1) % 4;
                s.crop = rotate_insets(s.crop, true);
            } else {
                s.rotation = (s.rotation + 3) % 4;
                s.crop = rotate_insets(s.crop, false);
            }
            self.mark_changed(i);
            self.editor.preview.dirty = true;
        }
        if export {
            self.open_export_dialog(vec![i]);
        }
        if let Some(flag) = Self::flag_key(ctx) {
            self.set_flag(&[i], flag);
            let what = match flag {
                Flag::Pick => "Picked",
                Flag::Reject => "Rejected",
                Flag::None => "Unflagged",
            };
            self.toast(format!("{what} {}", self.frames[i].name), false);
        }
        let path = self.frames[i].path.clone();
        if undo {
            self.history_step_for(&path, true);
        }
        if redo {
            self.history_step_for(&path, false);
        }
    }

    fn handle_view_shortcuts(&mut self, ctx: &egui::Context, _i: usize) {
        let (b, shift_b, j, strip, info, plus, minus) = ctx.input(|inp| {
            let cmd = inp.modifiers.command;
            let shift = inp.modifiers.shift;
            (
                inp.key_pressed(egui::Key::B) && !shift,
                inp.key_pressed(egui::Key::B) && shift,
                inp.key_pressed(egui::Key::J) && !cmd,
                !cmd && inp.key_pressed(egui::Key::F),
                !cmd && inp.key_pressed(egui::Key::I),
                inp.key_pressed(egui::Key::Plus) || inp.key_pressed(egui::Key::Equals),
                inp.key_pressed(egui::Key::Minus),
            )
        });
        if strip {
            self.editor.filmstrip = !self.editor.filmstrip;
        }
        if info {
            self.editor.info = !self.editor.info;
        }
        if b {
            self.editor.before = !self.editor.before;
            self.editor.split = false;
            self.editor.preview.dirty = true;
        }
        if shift_b {
            self.editor.split = !self.editor.split;
            self.editor.before = false;
            self.editor.preview.dirty = true;
        }
        if j {
            self.editor.clip_view = !self.editor.clip_view;
            self.editor.preview.dirty = true;
        }
        if plus {
            self.editor.zoom_req = Some(ZoomReq::Factor(1.5));
        }
        if minus {
            self.editor.zoom_req = Some(ZoomReq::Factor(1.0 / 1.5));
        }
    }

    fn handle_tool_shortcuts(&mut self, ctx: &egui::Context, i: usize) -> bool {
        let (left, right, esc, w, enter, c, q, kk, o, smaller, larger, delete) = ctx.input(|inp| {
            let cmd = inp.modifiers.command;
            (
                inp.key_pressed(egui::Key::ArrowLeft),
                inp.key_pressed(egui::Key::ArrowRight),
                inp.key_pressed(egui::Key::Escape),
                inp.key_pressed(egui::Key::W),
                inp.key_pressed(egui::Key::Enter),
                inp.key_pressed(egui::Key::C) && !cmd,
                !cmd && inp.key_pressed(egui::Key::Q),
                !cmd && inp.key_pressed(egui::Key::K),
                !cmd && inp.key_pressed(egui::Key::O),
                !cmd && inp.key_pressed(egui::Key::OpenBracket),
                !cmd && inp.key_pressed(egui::Key::CloseBracket),
                inp.key_pressed(egui::Key::Delete) || inp.key_pressed(egui::Key::Backspace),
            )
        });
        if c {
            if self.editor.crop().is_some() {
                self.apply_crop(i);
            } else {
                self.enter_crop(i);
            }
        }
        if enter && self.editor.crop().is_some() {
            self.apply_crop(i);
        } else if enter && (self.editor.heal().is_some() || self.editor.burn().is_some()) {
            self.editor.close_tool();
        }
        if q {
            self.toggle_heal(i);
        }
        if kk {
            self.toggle_burn(i);
        }
        if self.editor.burn().is_some() {
            if smaller || larger {
                self.step_burn_size(larger);
            }
            if o && let Some(b) = self.editor.burn_mut() {
                b.overlay = !b.overlay;
            }
        }
        if self.editor.heal().is_some() {
            if smaller || larger {
                self.step_heal_size(i, larger);
            }
            if delete {
                self.delete_heal_spot(i);
            }
        }
        if w {
            self.set_pick(if self.editor.pick() == Some(Pick::WhiteBalance) {
                None
            } else {
                Some(Pick::WhiteBalance)
            });
        }
        if esc {
            if let Some(c) = self.editor.crop_mut().filter(|c| c.level.on()) {
                c.level = crop::Level::Off;
            } else if self.editor.crop().is_some() {
                self.cancel_crop();
            } else if !matches!(self.editor.tool, Tool::None) {
                self.editor.close_tool();
            } else {
                self.leave_editor();
                return true;
            }
        }
        if left && self.editor.crop().is_none() {
            self.goto(i, -1);
            return true;
        }
        if right && self.editor.crop().is_none() {
            self.goto(i, 1);
            return true;
        }
        false
    }

    // ---- toolbar ----------------------------------------------------------------

    /// The roll's name, or its folder's when it has none.
    fn roll_name(&self) -> Option<String> {
        self.roll
            .info
            .as_ref()
            .map(|r| r.name.clone())
            .filter(|n| !n.trim().is_empty())
            .or_else(|| {
                self.folder
                    .as_ref()
                    .and_then(|f| f.file_name())
                    .map(|n| n.to_string_lossy().to_string())
            })
    }

    /// The frame's bar, built like the grid's: where you are on the left,
    /// what goes out of the roll in the far corner.
    fn toolbar(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        let ctx = ui.ctx().clone();
        let cropping = self.editor.crop().is_some();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let back_tip = if self.single_mode {
                "Close image (Esc)"
            } else {
                "Grid view (Esc)"
            };
            if widgets::bar_button(ui, Icon::Grid, back_tip, false, true, None).clicked() {
                self.leave_editor();
                return;
            }
            if !self.single_mode
                && let Some(roll) = self.roll_name()
            {
                let back = ui.scope(|ui| {
                    ui.set_max_width(220.0);
                    ui.add(
                        egui::Label::new(RichText::new(roll).color(theme::MUTED))
                            .truncate()
                            .sense(Sense::click()),
                    )
                    .on_hover_text("Back to the roll")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                });
                if back.inner {
                    self.leave_editor();
                    return;
                }
                ui.label(RichText::new("/").color(theme::MUTED));
            }
            // The frame's place in the roll, as "03 / 12"; its filename follows, secondary.
            let n = self.frames.len();
            let counter = if n > 1 {
                format!("{:02} / {}", i + 1, n)
            } else {
                format!("{:02}", i + 1)
            };
            ui.label(RichText::new(counter).font(theme::medium(13.5)));
            let name = self.frames[i].name.clone();
            ui.scope(|ui| {
                ui.set_max_width(240.0);
                ui.add(
                    egui::Label::new(RichText::new(name).small().color(theme::MUTED)).truncate(),
                );
            });
            // The frame's own stock, else the one it inherits from the roll.
            let stock = Some(self.frames[i].sc.metadata.film_stock.clone())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    self.roll
                        .info
                        .as_ref()
                        .map(|r| r.metadata.film_stock.clone())
                        .filter(|s| !s.trim().is_empty())
                });
            ui.add_space(6.0);
            // The chip is always there: with no stock yet it invites one.
            let empty = stock.is_none();
            let stock = stock.unwrap_or_else(|| "Add film stock".to_string());
            {
                let font = egui::TextStyle::Small.resolve(ui.style());
                // A small chevron after the stock says the chip opens something.
                const CHEVRON_W: f32 = 12.0;
                let size = ui
                    .painter()
                    .layout_no_wrap(stock.clone(), font.clone(), theme::MUTED)
                    .size();
                let (rect, resp) =
                    ui.allocate_exact_size(size + vec2(14.0 + CHEVRON_W, 6.0), Sense::click());
                let hot = resp.hovered() && !cropping;
                let (fill, ink) = if hot {
                    (theme::HOVER, theme::TEXT)
                } else if empty {
                    (theme::SURFACE, theme::FAINT)
                } else {
                    (theme::SURFACE, theme::MUTED)
                };
                ui.painter().rect_filled(rect, 5.0, fill);
                if hot {
                    ui.painter().rect_stroke(
                        rect,
                        5.0,
                        egui::Stroke::new(1.0, theme::PRESSED),
                        egui::StrokeKind::Inside,
                    );
                }
                let g = ui.painter().layout_no_wrap(stock, font, ink);
                let text_at = egui::pos2(rect.left() + 7.0, rect.center().y - g.size().y / 2.0);
                ui.painter().galley(text_at, g, ink);
                // Chevron: a small "v" at the right end of the chip.
                let cc = egui::pos2(rect.right() - CHEVRON_W / 2.0 - 2.0, rect.center().y);
                let (w, h) = (2.8, 1.6);
                ui.painter().line_segment(
                    [cc + vec2(-w, -h), cc + vec2(0.0, h)],
                    egui::Stroke::new(1.2, ink),
                );
                ui.painter().line_segment(
                    [cc + vec2(0.0, h), cc + vec2(w, -h)],
                    egui::Stroke::new(1.2, ink),
                );
                let tip = if empty {
                    "Add a film stock · click for film & roll details"
                } else {
                    "Film stock · click for film & roll details"
                };
                if resp
                    .on_hover_text(tip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !cropping
                {
                    self.editor.film_open = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Crop & straighten has its own Done and Cancel; nothing leaves meanwhile.
                if !cropping {
                    let tip = format!(
                        "Export a positive copy of this frame ({})",
                        widgets::shortcut(&ctx, egui::Modifiers::COMMAND, egui::Key::E)
                    );
                    if ui
                        .add(widgets::primary("Export").min_size(vec2(88.0, 0.0)))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.open_export_dialog(vec![i]);
                    }
                    let more = icon_button(
                        ui,
                        Icon::More,
                        "Copy, paste, defaults and more",
                        false,
                        true,
                    );
                    egui::Popup::menu(&more).show(|ui| self.defaults_menu(ui, i, s));
                }
                if self.editor.is_loading() || self.jobs.busy() > 0 {
                    ui.add_space(8.0);
                    ui.add(egui::Spinner::new().size(14.0).color(theme::MUTED));
                }
            });
        });
    }

    /// Recompute Temp / Tint for `s`'s WB mode on this frame: stored values
    /// only carry over for Custom WB, as when the plugin applies saved settings.
    fn refresh_wb(&self, i: usize, s: &mut Settings) {
        if s.wb_mode == WbMode::Custom {
            return;
        }
        (s.wb_temp, s.wb_tint) = self.frames[i].wb_values(s).unwrap_or((0.0, 0.0));
    }

    /// `resetSettings`: back to the positive, B+W or colour defaults,
    /// keeping the frame's source fields and engine preset.
    fn reset_edits(&self, i: usize, s: &mut Settings) {
        let keep = s.clone();
        *s = Settings::default();
        s.keep_frame_fields(&keep);
        if s.image_type == ImageType::Positive {
            s.apply_positive_defaults();
        } else if s.is_monochrome() {
            s.apply_mono_defaults();
        }
        self.refresh_wb(i, s);
    }

    /// The top bar's ⋯ menu: copy / paste, defaults, film details and unconvert.
    fn defaults_menu(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        let ctx = ui.ctx().clone();
        let cmd = egui::Modifiers::COMMAND;
        let key = |m, k| RichText::new(widgets::shortcut(&ctx, m, k)).color(theme::MUTED);
        let paste = self.clipboard.is_some();
        if ui
            .add(egui::Button::new("Copy settings").shortcut_text(key(cmd, egui::Key::C)))
            .clicked()
        {
            self.copy_settings();
            ui.close();
        }
        if ui
            .add_enabled(
                paste,
                egui::Button::new("Paste settings").shortcut_text(key(cmd, egui::Key::V)),
            )
            .clicked()
        {
            self.paste_settings_to(vec![i]);
        }
        if ui
            .add_enabled(
                paste,
                egui::Button::new("Paste to every frame")
                    .shortcut_text(key(cmd | egui::Modifiers::SHIFT, egui::Key::V)),
            )
            .on_hover_text("Sync the copied edit to the whole roll")
            .clicked()
        {
            self.paste_settings_to((0..self.frames.len()).collect());
        }
        ui.separator();
        if ui
            .button("Save as default")
            .on_hover_text("New frames start with these settings")
            .clicked()
        {
            // Like the plugin's saved defaults, leave out the frame's
            // source, colour model and crosstalk.
            let mut d = s.clone();
            d.keep_frame_fields(&Settings {
                image_type: d.image_type,
                film_base: d.film_base,
                film_base_sample: d.film_base_sample,
                ..Settings::default()
            });
            self.defaults.settings = d;
            let _ = crate::engine::sidecar::save_defaults(&self.defaults);
            self.toast("Saved as default settings", false);
            ui.close();
        }
        if ui
            .button("Apply default")
            .on_hover_text("Replace this frame's edits with the saved default")
            .clicked()
        {
            let keep = s.clone();
            *s = self.defaults.settings.clone();
            s.keep_frame_fields(&keep);
            self.refresh_wb(i, s);
            ui.close();
        }
        ui.separator();
        if ui
            .button("Film & roll…")
            .on_hover_text("Film details for the EXIF, and roll analysis")
            .clicked()
        {
            self.editor.film_open = true;
            ui.close();
        }
        let curves = self.editor.hist_view == HistView::Curves;
        if ui
            .selectable_label(curves, "Show print curves")
            .on_hover_text("Plot the per-channel print curves in place of the histogram")
            .clicked()
        {
            self.editor.hist_view = if curves {
                HistView::Histogram
            } else {
                HistView::Curves
            };
            ui.close();
        }
        if ui
            .add(
                egui::Button::new("Keyboard shortcuts")
                    .shortcut_text(RichText::new("?").color(theme::MUTED)),
            )
            .clicked()
        {
            self.shortcuts_open = true;
            ui.close();
        }
        if self.frames[i].sc.is_converted()
            && ui
                .button("Re-convert…")
                .on_hover_text("Choose the conversion options and analyse this frame again")
                .clicked()
        {
            self.frames[i].sc.settings = s.clone();
            self.open_convert_dialog(vec![i], false);
            ui.close();
        }
        if self.frames[i].sc.is_converted()
            && ui
                .button("Unconvert")
                .on_hover_text("Discard the analysis for this frame")
                .clicked()
        {
            self.unconvert(&[i]);
            ui.close();
        }
    }
}

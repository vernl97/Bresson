//! Editor View: fine-tune one frame. Layout: a light toolbar (navigation,
//! zoom, history on the left; title centred; geometry and export on the
//! right), a grey canvas with zoom / pan and an interactive crop mode, and a
//! sidebar holding the plugin's Convert / Edit / Advanced controls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;

use super::widgets::theme;
use super::{NlpApp, ProxyState, View};
use crate::engine::decode::SourceImage;
use crate::engine::settings::*;

mod bars;
mod burn;
mod canvas;
mod crop;
mod heal;
mod preview;
mod shortcuts;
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
}

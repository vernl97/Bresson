//! Editor View: fine-tune one frame. Layout: a light toolbar (navigation,
//! zoom, history on the left; title centred; geometry and export on the
//! right), a grey canvas with zoom / pan and an interactive crop mode, and a
//! sidebar holding the plugin's Convert / Edit / Advanced controls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;

use super::{NlpApp, ProxyState};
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
mod view;

use burn::BurnEdit;
#[cfg(test)]
pub(crate) use burn::BurnMode;
use canvas::{ZoomAnim, ZoomReq};
use crop::{CropEdit, CropGrid};
use heal::HealEdit;
use preview::PreviewCache;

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
    /// Display scale (screen points per preview pixel); `None` = fit.
    zoom: Option<f32>,
    pan: egui::Vec2,
    crop_grid: CropGrid,
    /// The Finishing section, across frames (section states reset per frame).
    finishing_open: bool,
    zoom_req: Option<ZoomReq>,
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
            self.preview.engine.dirty = true;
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
            self.preview.engine.dirty = true;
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
            zoom: None,
            pan: egui::Vec2::ZERO,
            crop_grid: CropGrid::default(),
            finishing_open: false,
            zoom_req: None,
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

    pub fn load(&mut self, path: &Path) {
        let (keep, view, strip, epoch) = (
            self.color_tab,
            self.hist_view,
            self.filmstrip,
            self.epoch + 1,
        );
        // Heal and dodge & burn stay on; the eyedropper and a pending crop
        // belong to the frame left.
        let tool = match std::mem::take(&mut self.tool) {
            Tool::Heal(h) => Tool::Heal(h.for_next_frame()),
            Tool::Burn(b) => Tool::Burn(b.for_next_frame()),
            _ => Tool::None,
        };
        let crop_grid = self.crop_grid;
        *self = Editor {
            path: Some(path.to_path_buf()),
            image: ProxyState::Loading,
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
        let m = self.preview.engine.neg.as_ref()?.local.as_ref()?;
        Some(
            m.iter()
                .fold((f32::MIN, f32::MAX), |(hi, lo), &v| (hi.max(v), lo.min(v))),
        )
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

    /// Settings the preview renders with (crop mode shows the uncropped,
    /// live-straightened frame).
    pub(crate) fn preview_settings(&self, i: usize) -> Settings {
        let mut s = self.session.frames[i].sc.settings.clone();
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
}

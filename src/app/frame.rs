//! Per-frame and app-state types shared across the GUI: the frame list
//! entries, window routing (`Screen`/`View`) and progress/toast state.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

use crate::engine::decode::SourceImage;
use crate::engine::pipeline::{self, AutoWb};
use crate::engine::settings::{Settings, WbMode};
use crate::engine::sidecar::Sidecar;

use super::auto::AutoConvert;

pub const THUMB_SIZE: usize = 360;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Folder,
    Editor,
}

/// A progress bar's count over batches that may overlap: a batch started
/// while one runs joins its count, and one started after it finished begins
/// a fresh count.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
}

impl Progress {
    pub fn start(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        if !self.running() {
            *self = Self::default();
        }
        self.total += n;
    }

    pub fn finish(&mut self, n: usize) {
        self.done += n;
    }

    pub fn running(&self) -> bool {
        self.done < self.total
    }

    pub fn fraction(&self) -> f32 {
        self.done.min(self.total) as f32 / self.total.max(1) as f32
    }
}

/// What fills the window: worked out from the view and what is open, in
/// `NlpApp::screen`, so the routing lives in one place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    /// First run, or nothing open and no rolls yet.
    Welcome,
    /// The Rolls start screen.
    Projects,
    /// A roll's grid, even while it is empty; also a set of lone files.
    Roll,
    Editor,
}

pub enum ProxyState {
    NotLoaded,
    Loading,
    Ready(Arc<SourceImage>),
    Failed(String),
}

pub struct Frame {
    pub path: PathBuf,
    pub name: String,
    pub sc: Sidecar,
    pub proxy: ProxyState,
    /// Small source used for thumbnails.
    pub thumb_src: Option<SourceImage>,
    pub thumb: Option<egui::TextureHandle>,
    pub thumb_dirty: bool,
    /// A print thumbnail is being rendered on the pool.
    pub thumb_rendering: bool,
    /// Time of the last unsaved change.
    pub dirty_since: Option<f64>,
    pub exporting: bool,
    /// No saved settings yet: the scan source is set from the file.
    pub source_auto: bool,
    /// Whether it converts by itself (see `auto.rs`).
    pub auto: AutoConvert,
    /// The thumbnail as the scanned negative (unconverted), made on demand.
    pub thumb_neg: Option<egui::TextureHandle>,
    /// The negative thumbnail is being rendered on the pool.
    pub thumb_neg_rendering: bool,
    /// The conversion this frame waits for, if any (see [`ConvertTicket`]).
    pub convert_ticket: Option<ConvertTicket>,
}

/// The latest conversion asked for a frame. A result carrying another
/// ticket was superseded (a newer conversion, Unconvert, a new scan source)
/// and is dropped, so it can't undo what happened since.
#[derive(Clone, Copy, Debug)]
pub struct ConvertTicket {
    pub id: u64,
    /// The geometry when the conversion was asked for: detected geometry
    /// applies only if the frame still has it, so a crop made meanwhile stays.
    pub crop: [f32; 4],
    pub straighten: f32,
    /// An automatic conversion: while it runs the frame is in flight.
    pub auto: bool,
}

impl Frame {
    pub fn proxy(&self) -> Option<Arc<SourceImage>> {
        match &self.proxy {
            ProxyState::Ready(p) => Some(p.clone()),
            _ => None,
        }
    }

    pub fn is_roll(&self) -> bool {
        self.sc.roll.is_some() && self.sc.settings.use_roll
    }

    /// Base colour the frame renders with.
    pub fn base_for(&self, src: &SourceImage) -> [f32; 3] {
        match &self.sc.analysis {
            Some(a) => a.base,
            None => pipeline::resolve_base(
                src,
                &self.sc.settings,
                self.is_roll().then(|| self.sc.roll.as_ref().unwrap().base),
            ),
        }
    }

    /// Apply the WB dropdown choice to Temp / Tint (`updateFilm`).
    pub fn apply_wb_mode(&mut self) {
        if let Some((t, n)) = self.wb_values(&self.sc.settings) {
            self.sc.settings.wb_temp = t;
            self.sc.settings.wb_tint = n;
        }
    }

    /// The auto WB candidates for the levels this frame renders with (see
    /// [`pipeline::auto_wb_for`]).
    pub fn auto_wb(&self, s: &Settings) -> Option<AutoWb> {
        pipeline::auto_wb_for(s, self.sc.analysis.as_ref(), self.sc.roll.as_ref())
    }

    /// Temp / Tint that `s.wb_mode` gives this frame (roll WB when rendering
    /// from the roll); `None` keeps the current values.
    pub fn wb_values(&self, s: &Settings) -> Option<(f32, f32)> {
        match self.auto_wb(s) {
            Some(w) => pipeline::wb_for_mode(s.wb_mode, &w),
            // Unconverted: film presets apply, the auto modes wait for analysis.
            None => pipeline::wb_for_mode(s.wb_mode, &Default::default()).filter(|_| {
                !matches!(
                    s.wb_mode,
                    WbMode::AutoNeutral
                        | WbMode::AutoWarm
                        | WbMode::AutoCool
                        | WbMode::AutoAvg
                        | WbMode::AutoMix
                )
            }),
        }
    }
}

pub struct Toast {
    pub text: String,
    pub until: f64,
    pub error: bool,
    /// A file the toast offers to show in Finder / Explorer.
    pub reveal: Option<PathBuf>,
}

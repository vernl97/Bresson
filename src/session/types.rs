//! GUI-independent session state: frames, rolls, dialogs and progress.
//!
//! Describes what a session holds, not how it is drawn; texture handles stay
//! in the app layer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::engine::decode::SourceImage;
use crate::engine::pipeline::{self, AutoWb};
use crate::engine::settings::{ExportSettings, Settings, Source, WbMode};
use crate::engine::sidecar::{RollInfo, Sidecar};

pub use super::images::{RenderedImage, RgbaImage};

pub const THUMB_SIZE: usize = 360;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Folder,
    Editor,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    Welcome,
    /// The Rolls start screen.
    Projects,
    /// A roll's grid, even while it is empty; also a set of lone files.
    Roll,
    Editor,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridFilter {
    #[default]
    All,
    Picks,
    Unflagged,
    Rejected,
}

/// A progress bar's count over batches that may overlap.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
}

impl Progress {
    pub fn start(&mut self, n: usize) {
        if n > 0 {
            if !self.running() {
                *self = Self::default();
            }
            self.total += n;
        }
    }

    pub fn finish(&mut self, n: usize) {
        self.done += n;
        debug_assert!(
            self.done <= self.total,
            "Progress::finish: done ({}) exceeds total ({})",
            self.done,
            self.total
        );
    }

    pub fn running(&self) -> bool {
        self.done < self.total
    }

    pub fn fraction(&self) -> f32 {
        self.done.min(self.total) as f32 / self.total.max(1) as f32
    }
}

pub enum ProxyState {
    NotLoaded,
    Loading,
    Ready(Arc<SourceImage>),
    Failed(String),
}

/// A share export in flight: the source frames still to come back, the files
/// written so far and the first error, reported as `ShareExported`.
#[derive(Default)]
pub struct ShareBatch {
    pub sources: Vec<PathBuf>,
    pub paths: Vec<PathBuf>,
    pub error: Option<String>,
}

/// The latest conversion asked for a frame; results carrying another ticket
/// are stale and dropped.
#[derive(Clone, Copy, Debug)]
pub struct ConvertTicket {
    pub id: u64,
    /// Geometry at request time: a crop made meanwhile invalidates detection.
    pub crop: [f32; 4],
    pub straighten: f32,
    /// An automatic conversion: while it runs the frame is in flight.
    pub auto: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Toast {
    pub text: String,
    pub until: f64,
    pub error: bool,
    /// A file the toast offers to show in Finder / Explorer.
    pub reveal: Option<PathBuf>,
}

/// Where the automatic roll pass is.
#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollPass {
    #[default]
    Waiting,
    Running,
    Done,
}

/// Whether a frame converts by itself (`ConvertTicket::auto` marks in-flight work).
#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoConvert {
    /// Converted on open, or by hand: it waits for the user.
    #[default]
    Off,
    /// Converts once its proxy loads; the roll pass balances these together.
    On,
    /// On, and waiting for the next batch.
    Queued,
}

/// Work the session does by itself: batches, the roll pass and waiting exports.
#[derive(Default)]
pub struct AutoState {
    /// When the oldest [`AutoConvert::Queued`] frame was queued.
    pub queued_since: Option<f64>,
    pub roll_pass: RollPass,
    /// EV spread when the roll pass ignored exposure metadata.
    pub exposure_note: Option<f64>,
    pub progress: Progress,
    /// Files of this folder that couldn't be read, for the shared toast.
    pub read_failures: Vec<String>,
    /// Frame, target and settings of exports waiting for conversion.
    pub export_waiting: Vec<(PathBuf, PathBuf, ExportSettings)>,
}

/// State of the Convert dialog shown before a folder-view conversion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConvertDialog {
    pub targets: Vec<usize>,
    pub as_roll: bool,
    pub settings: Settings,
}

/// The roll-info dialog, for the open roll or a folder's first open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RollDialog {
    pub dir: PathBuf,
    pub info: RollInfo,
    /// First open (title "New roll", Skip instead of Cancel).
    pub new: bool,
    pub source: Option<Source>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RollSummary {
    pub loaded: bool,
    pub exists: bool,
    pub info: Option<RollInfo>,
    pub count: usize,
    pub edited: Option<u64>,
}

impl Default for RollSummary {
    fn default() -> Self {
        Self {
            loaded: false,
            exists: true,
            info: None,
            count: 0,
            edited: None,
        }
    }
}

/// Roll-specific state of the open folder and the Projects list.
#[derive(Default)]
pub struct RollState {
    pub info: Option<RollInfo>,
    pub dialog: Option<RollDialog>,
    /// "New roll" banner over the grid on a folder's first open.
    pub banner: Option<RollDialog>,
    pub projects_open: bool,
    /// Per-roll rows of the Projects screen, loaded as they come into view.
    pub summaries: HashMap<PathBuf, RollSummary>,
}

pub struct Frame {
    pub path: PathBuf,
    pub name: String,
    pub sc: Sidecar,
    pub proxy: ProxyState,
    /// Small source used for thumbnails.
    pub thumb_src: Option<SourceImage>,
    pub thumb_dirty: bool,
    /// A print thumbnail is being rendered on the pool.
    pub thumb_rendering: bool,
    pub dirty_since: Option<f64>,
    pub exporting: bool,
    /// No saved settings yet: the scan source is set from the file.
    pub source_auto: bool,
    pub auto: AutoConvert,
    /// The negative thumbnail is ready (the image lives in the UI layer).
    pub thumb_neg_ready: bool,
    /// The negative thumbnail is being rendered on the pool.
    pub thumb_neg_rendering: bool,
    pub thumb_id: Option<u64>,
    pub thumb_neg_id: Option<u64>,
    /// The conversion this frame waits for, if any.
    pub convert_ticket: Option<ConvertTicket>,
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

    /// The auto WB candidates for the levels this frame renders with.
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

/// Sidebar sections that can be reset on their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditSection {
    /// White balance and tone together.
    Basic,
    Tone,
    WhiteBalance,
    /// Hyper Tone, glow, fade and clipping.
    PrintCharacter,
    /// Colour toning, saturation and LUT.
    Colour,
}

macro_rules! differs {
    ($s:expr, $r:expr; $($f:ident),*) => { false $(|| $s.$f != $r.$f)* };
}
macro_rules! take {
    ($s:expr, $r:expr; $($f:ident),*) => {{ $( $s.$f = $r.$f.clone(); )* }};
}

impl EditSection {
    pub fn title(self) -> &'static str {
        match self {
            EditSection::Basic => "Basic",
            EditSection::Tone => "Tone",
            EditSection::WhiteBalance => "White balance",
            EditSection::PrintCharacter => "Finishing",
            EditSection::Colour => "Colour",
        }
    }

    /// Whether `s` differs from the reference `r` in this section.
    pub fn modified(self, s: &Settings, r: &Settings) -> bool {
        match self {
            EditSection::Basic => {
                EditSection::Tone.modified(s, r) || EditSection::WhiteBalance.modified(s, r)
            }
            EditSection::Tone => differs!(s, r; tone_profile, print_exposure, brightness, contrast,
                highlights, shadows, whites, blacks),
            EditSection::WhiteBalance => s.wb_mode != r.wb_mode,
            EditSection::PrintCharacter => differs!(s, r; glow, fade, chroma_denoise),
            EditSection::Colour => {
                differs!(s, r; mid_cyan, mid_tint, mid_temp, high_cyan, high_tint,
                high_temp, high_range, shadow_cyan, shadow_tint, shadow_temp, shadow_range,
                lut, lut_strength, post_saturation)
            }
        }
    }

    /// Reset this section of `s` to the reference `r`.
    pub fn reset(self, s: &mut Settings, r: &Settings) {
        match self {
            EditSection::Basic => {
                EditSection::Tone.reset(s, r);
                EditSection::WhiteBalance.reset(s, r);
            }
            EditSection::Tone => take!(s, r; tone_profile, print_exposure, brightness, contrast,
                highlights, shadows, whites, blacks),
            EditSection::WhiteBalance => take!(s, r; wb_mode, wb_temp, wb_tint),
            EditSection::PrintCharacter => take!(s, r; glow, fade, chroma_denoise),
            EditSection::Colour => take!(s, r; mid_cyan, mid_tint, mid_temp, high_cyan, high_tint,
                high_temp, high_range, shadow_cyan, shadow_tint, shadow_temp, shadow_range,
                lut, lut_strength, post_saturation),
        }
    }
}

/// Rotate crop insets [l, t, r, b] with the image.
pub fn rotate_insets(c: [f32; 4], clockwise: bool) -> [f32; 4] {
    if clockwise {
        [c[3], c[0], c[1], c[2]]
    } else {
        [c[1], c[2], c[3], c[0]]
    }
}

/// One-line hint shown under the scan source.
pub fn source_instructions(s: Source) -> &'static str {
    match s {
        Source::DigitalCamera => {
            "The film base is neutralised automatically, or sample the unexposed border."
        }
        Source::VueScanRaw => "Sample the film border, or leave the film base on Auto.",
        Source::TifScan => "TIF scans are not white balanced: the film base stays off.",
        Source::LinearScan => "Linear (gamma 1.0) scans are read as stored; no preparation needed.",
    }
}

/// Short name for the scan source chip.
pub fn source_short(s: Source) -> &'static str {
    match s {
        Source::DigitalCamera => "Camera scan",
        Source::VueScanRaw => "VueScan / SilverFast",
        Source::TifScan => "TIF scan",
        Source::LinearScan => "Linear scan",
    }
}

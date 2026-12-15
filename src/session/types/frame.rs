use std::path::PathBuf;
use std::sync::Arc;

use crate::engine::decode::SourceImage;
use crate::engine::pipeline::{self, AutoWb};
use crate::engine::settings::{Settings, WbMode};
use crate::engine::sidecar::Sidecar;

use super::roll::AutoConvert;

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

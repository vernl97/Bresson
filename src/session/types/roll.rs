use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::engine::settings::{ExportSettings, Settings, Source};
use crate::engine::sidecar::RollInfo;

use super::progress::Progress;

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
    /// A never-opened folder is waiting for its Film & Roll dialog to close
    /// before automatic conversion starts.
    pub awaiting_film_dialog: bool,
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

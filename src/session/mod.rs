//! UI-independent application session: library state, background jobs,
//! conversion and export orchestration, undo/redo history, roll metadata,
//! batch edits, and editor session management.
//!
//! This layer has zero dependencies on the GUI framework or UI shell.
//! The UI renders from `Session`, forwards user intents via
//! [`Action`] / [`Session::dispatch`], and consumes [`SessionEvent`]s to update
//! GPU textures and view-local widgets.

pub mod action;
pub mod auto;
pub mod batch;
pub mod convert;
pub mod editor;
pub mod events;
pub mod export;
pub mod gpu_data;
pub mod history;
pub mod images;
pub mod jobs;
pub mod library;
mod lifecycle;
pub mod preview;
pub mod proxy;
pub mod results;
pub mod roll;
mod runtime;
pub mod snapshot;
mod summary;
pub(crate) mod tick;
pub mod tools;
pub mod types;
mod work;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_tests;

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;

use crate::engine::settings::{ExportSettings, Settings};
use crate::engine::sidecar::Defaults;

pub use action::Action;
pub use events::SessionEvent;
pub use history::History;
pub use images::{ImageRegistry, StoredImage, next_image_id};
#[cfg(test)]
pub use jobs::JobResult;
pub use jobs::{Jobs, Wake};
pub use proxy::render_frame_preview;
pub use roll::{COVER_FRAMES, roll_name, row_meta};
#[cfg(test)]
pub use roll::{pick_cover, pick_leads, time_ago};
pub use snapshot::{
    DefaultsSummary, EditorSnapshot, ExposurePromptSummary, FrameSummary, ProjectRow, ProxyKind,
    RollSnapshot, SectionState,
};
pub use types::{
    AutoConvert, AutoState, ConvertDialog, EditSection, Frame, GridFilter, Progress, ProxyState,
    RenderedImage, RgbaImage, RollDialog, RollPass, RollState, RollSummary, Screen, ShareBatch,
    Toast, View, source_instructions, source_short,
};

pub struct Session {
    pub view: View,
    pub folder: Option<PathBuf>,
    pub frames: Vec<Frame>,
    pub selected: BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub active: Option<usize>,
    pub jobs: Jobs,
    pub defaults: Defaults,
    pub clipboard: Option<Settings>,
    pub toasts: Vec<Toast>,
    /// Exports sent and finished, for the progress bar.
    pub export_progress: Progress,
    /// Exports waiting for a free slot on the pool: `(frame, target, settings)`.
    pub export_queue: VecDeque<(PathBuf, PathBuf, ExportSettings)>,
    /// Exports on the pool now, capped so their peak memory fits.
    pub exports_running: usize,
    /// The temp-folder export backing a macOS share action, while it runs.
    pub share: Option<ShareBatch>,
    /// Active grid filter (`All`, `Picks`, `Unflagged`, `Rejected`).
    pub filter: GridFilter,
    pub time: f64,
    /// Opened as a lone image: "back" returns to the welcome screen.
    pub single_mode: bool,
    pub export_targets: Option<Vec<usize>>,
    /// Open "Convert" dialog: the conversion options before analysis runs.
    pub convert_dialog: Option<ConvertDialog>,
    /// A roll conversion paused because its frames' exposures differ by
    /// more than 1 EV: the frames and the spread.
    pub exposure_prompt: Option<(Vec<jobs::ConvertItem>, f64)>,
    /// Roll info, its dialog, banner, and Projects screen summaries.
    pub roll: RollState,
    /// Conversions and exports the app runs by itself.
    pub auto: AutoState,
    /// Undo / redo of settings edits, editor and grid alike.
    pub history: History,
    /// Currently open editor frame path.
    pub editor_path: Option<PathBuf>,
    /// Last committed editor settings (baseline for the next undo step).
    pub editor_committed: Option<Settings>,
    /// Active edit transaction `(frame_path, settings_before)` started by
    /// `BeginEdit` and closed by `CommitEdit` / `CancelEdit`.
    pub edit_tx: Option<(PathBuf, Settings)>,
    /// The frame edited last and its settings, and the edit before that on a
    /// different frame (what "Previous" applies). Kept across frames.
    pub last_edit: Option<(PathBuf, Settings)>,
    pub prev_edit: Option<Settings>,
    /// Session-owned images (thumbnails and overlays) by id; the UI holds
    /// textures, never pixels, and releases ids when it drops them.
    pub images: ImageRegistry,
    /// Each project's cover images by id (see [`Session::images`]). Covers
    /// are replaced as a set, releasing the images they replace.
    pub covers: HashMap<PathBuf, Vec<u64>>,
    /// The open editor's decoded preview image, while it is loaded.
    pub editor_image: ProxyState,
    /// Bumped whenever the session changes in a way a snapshot consumer
    /// must re-read: every dispatched action, and every tick that either
    /// produced events or still has work running.
    revision: u64,
    /// The config directory defaults were loaded from, when explicit.
    pub(crate) config_dir: Option<PathBuf>,
    /// Cached path → frame index map for O(1) lookups; falls back to a scan
    /// when absent or stale (tests inject frames directly).
    pub(crate) path_index: HashMap<PathBuf, usize>,
    /// Cached work tallies so idle ticks skip full frame scans.
    pub(crate) work: work::WorkCounts,
    /// Frame paths whose cached grid thumbnail was requested.
    pub(crate) thumbs_requested: HashSet<PathBuf>,
    events: Vec<SessionEvent>,
}

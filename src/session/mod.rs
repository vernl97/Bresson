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
pub mod preview;
pub mod proxy;
pub mod results;
pub mod roll;
pub mod snapshot;
mod summary;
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
use crate::engine::sidecar::{self, Defaults};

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

impl Session {
    /// Start an interactive session: loads persisted defaults, prunes gone
    /// temporary projects, and opens `open` (or the Projects screen).
    pub fn new(wake: Wake, open: Option<PathBuf>) -> Self {
        let mut defaults = sidecar::load_defaults();
        // Temp rolls that are gone (older test runs) don't belong in Projects.
        let tmp = std::env::temp_dir();
        defaults
            .projects
            .retain(|p| p.is_dir() || !p.starts_with(&tmp));
        if defaults.projects.is_empty()
            && let Some(last) = defaults.last_folder.clone().filter(|p| p.is_dir())
        {
            sidecar::remember_project(&mut defaults, &last);
        }
        let mut session = Self::with_defaults(wake, defaults);
        if open.is_none() {
            session.dispatch(Action::ShowProjects);
        }
        if let Some(p) = open {
            if p.is_dir() {
                session.open_folder(&p);
            } else if p.is_file() {
                session.open_files(vec![p]);
            }
        }
        session
    }

    /// Start an interactive session against an explicit config directory
    /// (a sandboxed app container, a test harness): like [`Session::new`]
    /// but defaults load from `config`, which the session remembers.
    pub fn open_with(wake: Wake, config: PathBuf, open: Option<PathBuf>) -> Self {
        let mut defaults = sidecar::load_defaults_from(&config);
        // Temp rolls that are gone (older test runs) don't belong in Projects.
        let tmp = std::env::temp_dir();
        defaults
            .projects
            .retain(|p| p.is_dir() || !p.starts_with(&tmp));
        if defaults.projects.is_empty()
            && let Some(last) = defaults.last_folder.clone().filter(|p| p.is_dir())
        {
            sidecar::remember_project(&mut defaults, &last);
        }
        let mut session = Self::with_defaults(wake, defaults);
        session.config_dir = Some(config);
        if open.is_none() {
            session.dispatch(Action::ShowProjects);
        }
        if let Some(p) = open {
            if p.is_dir() {
                session.open_folder(&p);
            } else if p.is_file() {
                session.open_files(vec![p]);
            }
        }
        session
    }

    /// Construct a bare session with no persisted defaults and a no-op wake
    /// callback. Ideal for headless tests and non-GUI drivers.
    pub fn headless() -> Self {
        Self::with_defaults(std::sync::Arc::new(|| {}), Defaults::default())
    }

    /// Construct a session with explicit wake callback and defaults.
    fn with_defaults(wake: Wake, defaults: Defaults) -> Self {
        Self {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(wake),
            defaults,
            clipboard: None,
            toasts: Vec::new(),
            export_progress: Progress::default(),
            export_queue: VecDeque::new(),
            exports_running: 0,
            share: None,
            filter: GridFilter::All,
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            exposure_prompt: None,
            roll: RollState::default(),
            auto: AutoState::default(),
            history: History::default(),
            editor_path: None,
            editor_committed: None,
            edit_tx: None,
            last_edit: None,
            prev_edit: None,
            images: ImageRegistry::default(),
            covers: HashMap::default(),
            editor_image: ProxyState::NotLoaded,
            revision: 0,
            config_dir: None,
            path_index: HashMap::new(),
            work: work::WorkCounts::default(),
            thumbs_requested: HashSet::new(),
            events: Vec::new(),
        }
    }

    /// State-transition invariants, checked in debug builds at the exit of
    /// every dispatched action: selection indices must point at live frames.
    pub fn debug_assert_invariants(&self) {
        for &i in &self.selected {
            debug_assert!(
                i < self.frames.len(),
                "selected frame index {i} out of range ({} frames)",
                self.frames.len()
            );
        }
        if let Some(i) = self.active {
            debug_assert!(
                i < self.frames.len(),
                "active frame index {i} out of range ({} frames)",
                self.frames.len()
            );
        }
        if let Some(i) = self.anchor {
            debug_assert!(
                i < self.frames.len(),
                "anchor frame index {i} out of range ({} frames)",
                self.frames.len()
            );
        }
    }

    pub fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    /// Advance background orchestration: drain finished jobs, pump proxy/export
    /// queues, run auto-conversion, schedule dirty thumbnails, and autosave.
    pub fn tick(&mut self, visible_frames: &[usize], negatives_shown: bool) {
        let events_before = self.events.len();
        self.ensure_work();
        self.poll_jobs();
        self.pump_thumbs(visible_frames);
        self.pump_proxies(visible_frames);
        self.pump_exports();
        self.auto_tick(visible_frames);
        self.render_thumbs();
        self.render_negative_thumbs(negatives_shown);
        self.autosave();
        if self.events.len() > events_before || self.needs_repaint() {
            self.bump_revision();
        }
    }

    /// The session revision snapshot consumers compare against: it changes
    /// whenever the session changed, including busy transitions that emit no
    /// event (a proxy starting to load, say).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Mark the session changed for snapshot consumers.
    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Drop the image stored under `id`, once a UI that fetched it outside a
    /// snapshot slot has its own copy. Thumbnails and covers are session
    /// managed: they are released when replaced or cleared, never here.
    pub fn release_image(&mut self, id: u64) -> bool {
        self.images.release(id)
    }

    /// The open editor's decoded preview image, while it has loaded.
    pub fn editor_source(&self) -> Option<&std::sync::Arc<crate::engine::decode::SourceImage>> {
        match &self.editor_image {
            ProxyState::Ready(s) => Some(s),
            _ => None,
        }
    }

    /// Whether background work or a pending auto batch wants periodic ticks.
    pub fn needs_repaint(&self) -> bool {
        self.jobs.busy() > 0 || self.auto.queued_since.is_some()
    }

    pub fn push_event(&mut self, ev: SessionEvent) {
        self.events.push(ev);
    }

    pub fn take_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn screen(&self) -> Screen {
        if self.view == View::Editor {
            return Screen::Editor;
        }
        // An open roll shows its (maybe still empty) grid.
        let open_roll = self.folder.is_some() && !self.single_mode && !self.roll.projects_open;
        if !self.frames.is_empty() || open_roll {
            Screen::Roll
        } else if self.roll.projects_open && !self.defaults.projects.is_empty() {
            Screen::Projects
        } else {
            Screen::Welcome
        }
    }

    /// Whether a session-owned modal dialog is open.
    pub fn has_modal(&self) -> bool {
        self.export_targets.is_some()
            || self.convert_dialog.is_some()
            || self.exposure_prompt.is_some()
            || self.roll.dialog.is_some()
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        let until = self.time + if error { 8.0 } else { 4.0 };
        self.toasts.push(Toast {
            text: text.into(),
            until,
            error,
            reveal: None,
        });
    }

    /// Drop expired toast messages.
    pub fn prune_toasts(&mut self) {
        let now = self.time;
        self.toasts.retain(|t| t.until > now);
    }

    /// Report a file that couldn't be read. Failures arriving together
    /// share one toast instead of one each.
    pub fn read_failed(&mut self, name: String) {
        let until = self.time + 8.0;
        self.auto.read_failures.push(name);
        let names = &self.auto.read_failures;
        let text = match names.len() {
            1 => format!("Couldn't read {}", names[0]),
            n => format!("Couldn't read {n} files: {}", names.join(", ")),
        };
        let live = self
            .toasts
            .iter_mut()
            .find(|t| t.error && t.text.starts_with("Couldn't read"));
        match live {
            Some(t) => (t.text, t.until) = (text, until),
            None => self.toasts.push(Toast {
                text,
                until,
                error: true,
                reveal: None,
            }),
        }
    }

    /// Flush all pending saves before shutdown.
    pub fn flush_on_close(&mut self) {
        self.dispatch(Action::SaveAll);
        sidecar::flush();
    }
}

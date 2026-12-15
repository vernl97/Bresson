use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;

use crate::engine::sidecar::{self, Defaults};

use super::types::{AutoState, ConvertDialog, Frame, GridFilter, Progress, ProxyState};
use super::{Action, History, ImageRegistry, Jobs, RollState, Session, ShareBatch, View, Wake};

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
            frames: Vec::<Frame>::new(),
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
            share: None::<ShareBatch>,
            filter: GridFilter::All,
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None::<ConvertDialog>,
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
            work: super::work::WorkCounts::default(),
            thumbs_requested: HashSet::new(),
            events: Vec::new(),
        }
    }
}

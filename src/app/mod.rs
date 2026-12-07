//! NLP Studio GUI: a Folder View for browsing / batch-editing a set of scans
//! and an Editor View for fine-tuning a single frame.

mod auto;
mod editor;
mod export_dialog;
mod folder;
mod gpu;
mod grid;
mod history;
mod jobs;
mod picker;
mod roll;
mod scan_panel;
mod scanner;
mod shortcuts;
mod widgets;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;

use crate::engine::decode::{self, SourceImage};
use crate::engine::pipeline::{self, AutoWb, Renderer};
use crate::engine::settings::{CropAspect, ExportSettings, OutputSpace, Settings, WbMode};
use crate::engine::sidecar::{self, Defaults, Sidecar};
use jobs::{JobResult, Jobs};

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
/// [`NlpApp::screen`], so the routing lives in one place.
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
    /// Time of the last unsaved change.
    pub dirty_since: Option<f64>,
    pub exporting: bool,
    /// No saved settings yet: the scan source is set from the file.
    pub source_auto: bool,
    /// Whether it converts by itself (see `auto.rs`).
    pub auto: auto::AutoConvert,
    /// The thumbnail as the scanned negative (unconverted), made on demand.
    pub thumb_neg: Option<egui::TextureHandle>,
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

pub struct NlpApp {
    pub view: View,
    pub folder: Option<PathBuf>,
    pub frames: Vec<Frame>,
    pub selected: BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub active: Option<usize>,
    pub jobs: Jobs,
    pub defaults: Defaults,
    pub clipboard: Option<Settings>,
    pub editor: editor::Editor,
    pub toasts: Vec<Toast>,
    /// The keyboard shortcut sheet is showing.
    pub shortcuts_open: bool,
    /// Exports sent and finished, for the progress bar.
    pub export_progress: Progress,
    pub thumb_size: f32,
    /// Grid filter, quick look and the other grid view state.
    pub grid: folder::GridState,
    pub time: f64,
    /// Opened as a lone image: "back" returns to the welcome screen.
    pub single_mode: bool,
    pub export_targets: Option<Vec<usize>>,
    /// Open "Convert" dialog: the conversion options before analysis runs.
    pub convert_dialog: Option<folder::ConvertDialog>,
    /// A roll conversion paused because its frames' exposures differ by
    /// more than 1 EV: the frames and the spread.
    pub exposure_prompt: Option<(Vec<jobs::ConvertItem>, f64)>,
    /// Name being typed for a new export preset.
    pub preset_draft: Option<String>,
    /// Roll info, its dialog and the Projects screen.
    pub roll: roll::RollState,
    /// The editor preview is drawn on the GPU (wgpu available).
    pub gpu: bool,
    /// Conversions and exports the app runs by itself.
    pub auto: auto::AutoState,
    /// Undo / redo of settings edits, editor and grid alike.
    pub history: history::History,
    /// The Scan panel and its scanner worker.
    pub scan: scan_panel::ScanState,
}

impl NlpApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        widgets::theme::apply(&cc.egui_ctx);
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
        let mut app = Self {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(cc.egui_ctx.clone()),
            defaults,
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            scan: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: gpu::install(cc),
        };
        if open.is_none() {
            app.show_projects();
        }
        if let Some(p) = open {
            if p.is_dir() {
                app.open_folder(&p);
            } else if p.is_file() {
                app.open_files(vec![p]);
            }
        }
        app
    }

    pub fn screen(&self) -> Screen {
        if self.view == View::Editor {
            return Screen::Editor;
        }
        // An open roll shows its (maybe still empty) grid, so its Scan button is reachable.
        let open_roll = self.folder.is_some() && !self.single_mode && !self.roll.projects_open;
        if !self.frames.is_empty() || open_roll {
            Screen::Roll
        } else if self.roll.projects_open && !self.defaults.projects.is_empty() {
            Screen::Projects
        } else {
            Screen::Welcome
        }
    }

    /// A modal dialog is up: the keyboard shortcuts of the screen under it
    /// wait. Every modal belongs here.
    pub fn modal_open(&self) -> bool {
        self.shortcuts_open
            || self.export_targets.is_some()
            || self.convert_dialog.is_some()
            || self.exposure_prompt.is_some()
            || self.roll.dialog.is_some()
            || self.editor.film_open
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

    /// Report a file that couldn't be read. Failures arriving together
    /// share one toast instead of one each.
    fn read_failed(&mut self, name: String) {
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

    // ---- library --------------------------------------------------------------

    pub fn open_folder(&mut self, dir: &Path) {
        let files = jobs::folder_scans(dir);
        self.load_frames(files, dir);
        self.single_mode = false;
        self.defaults.last_folder = Some(dir.to_path_buf());
        sidecar::remember_project(&mut self.defaults, dir);
        let _ = sidecar::save_defaults(&self.defaults);
        self.roll.projects_open = false;
        if self.roll.info.is_none() {
            self.offer_new_roll(dir);
        }
    }

    /// Open individual image file(s) without the rest of their folder.
    /// A single image goes straight to the editor.
    pub fn open_files(&mut self, files: Vec<PathBuf>) {
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter(|p| p.is_file() && decode::is_supported(p))
            .collect();
        let Some(first) = files.first() else {
            self.toast("Unsupported file type", true);
            return;
        };
        let dir = first.parent().unwrap_or(Path::new(".")).to_path_buf();
        let single = files.len() == 1;
        self.load_frames(files, &dir);
        self.single_mode = single;
        if single {
            self.open_editor(0);
        }
    }

    /// One chooser for files or a folder (welcome screen).
    pub fn choose_anything(&mut self) {
        let start = self
            .folder
            .clone()
            .or_else(|| self.defaults.last_folder.clone());
        let picked = picker::pick_files_or_folder(start.as_deref());
        if let Some(dir) = picked.iter().find(|p| p.is_dir()).cloned() {
            self.open_folder(&dir);
        } else if !picked.is_empty() {
            self.open_files(picked);
        }
    }

    pub fn choose_files(&mut self) {
        let start = self
            .folder
            .clone()
            .or_else(|| self.defaults.last_folder.clone());
        let files = picker::pick_files(start.as_deref());
        if !files.is_empty() {
            self.open_files(files);
        }
    }

    /// A frame for `path` in the open roll: its sidecar, or new settings with
    /// the roll's film details.
    fn new_frame(&self, path: PathBuf) -> Frame {
        let roll_meta = self.roll.info.as_ref().map(|r| r.metadata.clone());
        let loaded = sidecar::load(&path);
        let source_auto = loaded.is_none();
        let mut sc = loaded.unwrap_or_else(|| Sidecar {
            settings: self.defaults.settings.clone(),
            metadata: roll_meta.unwrap_or_default(),
            ..Default::default()
        });
        if decode::is_raw(&path) || sc.analysis.is_some() {
        } else if source_auto {
            // Bitmap scans: Lightroom WB must not be applied; mirror that default.
            sc.settings.film_base = crate::engine::settings::FilmBase::Off;
            sc.settings.source = crate::engine::settings::Source::TifScan;
        }
        // Not converted when the folder opened: cropped and converted by
        // itself until the user converts it by hand.
        let auto = if sc.is_converted() {
            auto::AutoConvert::Off
        } else {
            auto::AutoConvert::On
        };
        Frame {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            path,
            sc,
            proxy: ProxyState::NotLoaded,
            thumb_src: None,
            thumb: None,
            thumb_dirty: true,
            dirty_since: None,
            exporting: false,
            source_auto,
            auto,
            thumb_neg: None,
            convert_ticket: None,
        }
    }

    /// What a conversion of frame `i` needs, with a new ticket that makes any
    /// conversion of it still running stale.
    pub fn convert_item(&mut self, i: usize, auto: bool) -> jobs::ConvertItem {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let f = &mut self.frames[i];
        f.convert_ticket = Some(ConvertTicket {
            id,
            crop: f.sc.settings.crop,
            straighten: f.sc.settings.straighten,
            auto,
        });
        jobs::ConvertItem {
            path: f.path.clone(),
            proxy: f.proxy(),
            settings: f.sc.settings.clone(),
            ticket: id,
            auto,
        }
    }

    /// A frame the scanner just wrote into the open roll: it joins the grid,
    /// converts as its proxy loads, and the roll is balanced again.
    pub fn add_scanned_frame(&mut self, path: PathBuf) {
        if self.index_of(&path).is_some() || self.folder.as_deref() != path.parent() {
            return;
        }
        let frame = self.new_frame(path);
        self.frames.push(frame);
        let i = self.frames.len() - 1;
        self.request_thumb(i);
        self.pump_proxies();
        if self.auto.roll_pass == auto::RollPass::Done {
            self.auto.roll_pass = auto::RollPass::Waiting;
        }
    }

    pub(super) fn load_frames(&mut self, files: Vec<PathBuf>, dir: &Path) {
        self.save_all();
        // The scanner writes into the open roll: release it when another opens.
        if self.folder.as_deref() != Some(dir) {
            self.close_scan_panel();
        }
        // Exports still waiting for their conversion go with the old frames;
        // count them out so the progress bar ends.
        let dropped = self.auto.export_waiting.len();
        if dropped > 0 {
            self.export_progress.finish(dropped);
            self.toast(
                format!("Cancelled {dropped} export(s) waiting for their conversion"),
                true,
            );
        }
        // Dialogs and grid state that point at the old frames by index.
        self.convert_dialog = None;
        self.exposure_prompt = None;
        self.export_targets = None;
        self.roll.dialog = None;
        self.grid.reset_for_roll();
        // The frames below read their sidecars back from disk.
        sidecar::flush();
        jobs::set_network_folder(dir);
        let _ = std::fs::create_dir_all(dir.join("NLP"));
        self.roll.info = sidecar::load_roll_info(dir);
        self.roll.banner = None;
        self.roll.covers.clear();
        self.frames = files.into_iter().map(|path| self.new_frame(path)).collect();
        self.folder = Some(dir.to_path_buf());
        self.selected.clear();
        self.active = None;
        self.anchor = None;
        self.view = View::Folder;
        self.editor = editor::Editor::default();
        self.auto = Default::default();
        self.history = Default::default();
        for i in 0..self.frames.len() {
            self.request_thumb(i);
        }
        self.pump_proxies();
    }

    /// Start proxy loads for the frames the grid shows first, then the rest in
    /// order, keeping only a few decodes in flight at once. Called every frame.
    fn pump_proxies(&mut self) {
        let cap = jobs::proxy_concurrency();
        let mut loading = self
            .frames
            .iter()
            .filter(|f| matches!(f.proxy, ProxyState::Loading))
            .count();
        if loading >= cap {
            return;
        }
        let visible: Vec<usize> = self
            .jobs
            .ctx()
            .data(|d| d.get_temp(egui::Id::new(folder::GRID_VISIBLE)))
            .unwrap_or_default();
        let rest = (0..self.frames.len()).filter(|i| !visible.contains(i));
        let order: Vec<usize> = visible.iter().copied().chain(rest).collect();
        for i in order {
            if loading >= cap {
                break;
            }
            if matches!(
                self.frames.get(i).map(|f| &f.proxy),
                Some(ProxyState::NotLoaded)
            ) {
                self.request_proxy(i);
                loading += 1;
            }
        }
    }

    pub fn request_proxy(&mut self, i: usize) {
        let f = &mut self.frames[i];
        if !matches!(f.proxy, ProxyState::NotLoaded) {
            return;
        }
        f.proxy = ProxyState::Loading;
        let path = f.path.clone();
        self.jobs.spawn(move || {
            let result = jobs::load_proxy_and_thumb(&path)
                .map(|(p, t)| (Arc::new(p), t))
                .map_err(|e| format!("{e:#}"));
            JobResult::Proxy { path, result }
        });
    }

    /// Read the cached thumbnail source of a frame. These jobs are cheap, so
    /// they are queued ahead of the proxies and the grid fills in first.
    fn request_thumb(&self, i: usize) {
        let path = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let thumb = jobs::read_thumb(&path);
            JobResult::Thumb { path, thumb }
        });
    }

    /// Set the scan source of a frame without saved settings from its file
    /// (raw → digital camera, bitmap → TIF scan).
    fn auto_source(&mut self, i: usize, src: &SourceImage) {
        use crate::engine::settings::{FilmBase, Source};
        let f = &mut self.frames[i];
        if !f.source_auto {
            return;
        }
        f.source_auto = false;
        let detected = pipeline::detect_source(src);
        if f.sc.settings.source != detected {
            f.sc.settings.source = detected;
            f.sc.settings.film_base = match detected {
                Source::TifScan | Source::LinearScan => FilmBase::Off,
                _ => FilmBase::Auto,
            };
            f.thumb_dirty = true;
            if self.editor.path.as_ref() == Some(&f.path) {
                self.editor.invalidate();
            }
        }
    }

    pub fn index_of(&self, p: &Path) -> Option<usize> {
        self.frames.iter().position(|f| f.path == p)
    }

    pub fn mark_changed(&mut self, i: usize) {
        let t = self.time;
        let f = &mut self.frames[i];
        f.dirty_since = Some(t);
        f.thumb_dirty = true;
    }

    pub fn save_frame(&mut self, i: usize) {
        let f = &mut self.frames[i];
        f.dirty_since = None;
        if let Err(e) = sidecar::save_queued(&f.path, &f.sc) {
            let msg = format!("Could not save settings for {}: {e:#}", f.name);
            self.toast(msg, true);
        }
    }

    pub fn save_all(&mut self) {
        for i in 0..self.frames.len() {
            if self.frames[i].dirty_since.is_some() {
                self.save_frame(i);
            }
        }
    }

    fn autosave(&mut self) {
        for msg in sidecar::take_save_errors() {
            self.toast(msg, true);
        }
        for i in 0..self.frames.len() {
            if let Some(t) = self.frames[i].dirty_since
                && self.time - t > 0.8
            {
                self.save_frame(i);
            }
        }
    }

    // ---- conversion -----------------------------------------------------------

    pub fn convert(&mut self, idx: Vec<usize>, as_roll: bool) {
        if idx.is_empty() {
            return;
        }
        self.auto_release(&idx);
        let items: Vec<_> = idx.iter().map(|&i| self.convert_item(i, false)).collect();
        self.convert_started(idx.len());
        self.jobs.spawn(move || jobs::convert(items, as_roll, true));
    }

    pub fn unconvert(&mut self, idx: &[usize]) {
        self.auto_release(idx);
        for &i in idx {
            let f = &mut self.frames[i];
            // A conversion still running would convert it again.
            f.convert_ticket = None;
            f.sc.analysis = None;
            f.sc.roll = None;
            f.sc.settings.use_roll = false;
            self.mark_changed(i);
        }
        self.editor.invalidate();
    }

    // ---- export -------------------------------------------------------------------

    /// Render the given frames (or all, if empty) onto one JPEG in the
    /// project folder.
    pub fn make_contact_sheet(&mut self, idx: Vec<usize>) {
        let idx: Vec<usize> = if idx.is_empty() {
            (0..self.frames.len()).collect()
        } else {
            idx
        };
        let jobs: Vec<_> = idx
            .iter()
            .filter_map(|&i| {
                let f = &self.frames[i];
                let src = f.thumb_src.clone()?;
                Some((
                    f.name.clone(),
                    src,
                    f.sc.settings.clone(),
                    f.sc.analysis.clone(),
                    f.sc.roll.clone(),
                ))
            })
            .collect();
        let Some(first) = idx.first().map(|&i| self.frames[i].path.clone()) else {
            return;
        };
        if jobs.is_empty() {
            self.toast("Frames are still loading", true);
            return;
        }
        let dir = sidecar::project_dir(&first);
        let stem = self
            .folder
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "roll".into());
        let out = dir.join(format!("{stem}_contact_sheet.jpg"));
        self.jobs.spawn(move || {
            use rayon::prelude::*;
            let tiles: Vec<_> = jobs
                .into_par_iter()
                .map(|(name, src, s, a, roll)| {
                    let base = match &a {
                        Some(a) => a.base,
                        None => pipeline::resolve_base(&src, &s, None),
                    };
                    let neg = pipeline::prepare_negative(&src, &s, base);
                    let levels = pipeline::levels_for(&s, a.as_ref(), roll.as_ref());
                    let r = Renderer::new(&s, levels.as_ref(), OutputSpace::Srgb);
                    crate::engine::contact::Tile {
                        name,
                        w: neg.width,
                        h: neg.height,
                        px: r.render(&neg, 0.0),
                    }
                })
                .collect();
            let res = std::fs::create_dir_all(&dir)
                .map_err(anyhow::Error::from)
                .and_then(|_| crate::engine::contact::write_sheet(&out, &tiles))
                .map(|_| out)
                .map_err(|e| format!("{e:#}"));
            JobResult::ContactSheet(res)
        });
    }

    pub fn open_export_dialog(&mut self, targets: Vec<usize>) {
        if targets.is_empty() {
            return;
        }
        self.export_targets = Some(targets);
    }

    /// Export frames `idx`. Unconverted frames are converted first and
    /// exported when their analysis arrives.
    pub fn export_with_settings(&mut self, idx: Vec<usize>, ex: ExportSettings) {
        let items: Vec<_> = idx
            .iter()
            .map(|&i| (self.frames[i].path.as_path(), &self.frames[i].sc.metadata))
            .collect();
        let targets = crate::engine::export::batch_paths(&items, &ex);
        let mut n = 0;
        let mut unconverted = Vec::new();
        for (i, target) in idx.into_iter().zip(targets) {
            let f = &mut self.frames[i];
            if f.exporting {
                continue;
            }
            f.exporting = true;
            n += 1;
            if f.sc.is_converted() {
                self.spawn_export(i, target, ex.clone());
            } else {
                unconverted.push(i);
                self.auto
                    .export_waiting
                    .push((f.path.clone(), target, ex.clone()));
            }
        }
        self.convert(unconverted, false);
        self.export_progress.start(n);
    }

    pub fn spawn_export(&mut self, i: usize, target: PathBuf, ex: ExportSettings) {
        let f = &self.frames[i];
        let (path, s, a, roll, meta) = (
            f.path.clone(),
            f.sc.settings.clone(),
            f.sc.analysis.clone(),
            f.sc.roll.clone(),
            f.sc.metadata.clone(),
        );
        self.jobs.spawn(move || {
            let result = crate::engine::export::export_frame(
                &path,
                &s,
                a.as_ref(),
                roll.as_ref(),
                &meta,
                &ex,
                &target,
            )
            .map_err(|e| format!("{e:#}"));
            JobResult::Exported { path, result }
        });
    }


    // ---- job results ------------------------------------------------------------

    /// A conversion came back. Frames whose ticket has moved on since it was
    /// asked for keep what happened in the meantime; see [`ConvertTicket`].
    pub(super) fn on_converted(
        &mut self,
        frames: Vec<jobs::ConvertedFrame>,
        roll: Option<sidecar::RollData>,
        errors: Vec<jobs::ConvertError>,
        auto: bool,
    ) {
        // A conversion of a roll that has since closed: its frames are
        // gone, and it is not part of this roll's progress.
        let mut paths = frames
            .iter()
            .map(|f| &f.path)
            .chain(errors.iter().map(|e| &e.path));
        if !(frames.is_empty() && errors.is_empty()) && paths.all(|p| self.index_of(p).is_none()) {
            return;
        }
        self.auto.progress.finish(frames.len() + errors.len());
        if auto && roll.is_some() && self.auto.roll_pass == auto::RollPass::Running {
            self.auto.roll_pass = auto::RollPass::Done;
        }
        // Frames that couldn't be read: nothing is in flight for them any
        // more, and exports waiting for them are cancelled below.
        for e in errors {
            if let Some(i) = self.index_of(&e.path) {
                let f = &mut self.frames[i];
                if f.convert_ticket.is_some_and(|t| t.id == e.ticket) {
                    f.convert_ticket = None;
                }
                if !matches!(f.proxy, ProxyState::Ready(_)) {
                    f.proxy = ProxyState::Failed(e.message.clone());
                }
            }
            self.toast(e.message, true);
        }
        let mut n = 0;
        for cf in frames {
            let Some(i) = self.index_of(&cf.path) else {
                continue;
            };
            let f = &mut self.frames[i];
            if !matches!(f.proxy, ProxyState::Ready(_)) {
                let src = cf.src;
                let (d, w, h) = decode::downscale(&src.data, src.width, src.height, THUMB_SIZE);
                f.thumb_src = Some(SourceImage {
                    data: d,
                    width: w,
                    height: h,
                    ..(*src).clone()
                });
                f.proxy = ProxyState::Ready(src);
            }
            let ticket = match f.convert_ticket {
                Some(t) if t.id == cf.ticket => t,
                _ => {
                    self.stale_conversion(i);
                    continue;
                }
            };
            f.convert_ticket = None;
            let s = &mut f.sc.settings;
            if let Some(d) = cf.detected
                && (s.crop, s.straighten) == (ticket.crop, ticket.straighten)
                && (d.crop, d.straighten) != (s.crop, s.straighten)
            {
                (s.crop, s.straighten) = (d.crop, d.straighten);
                s.crop_aspect = CropAspect::Free;
            }
            f.sc.analysis = Some(cf.analysis);
            f.sc.roll = roll.clone();
            f.sc.settings.use_roll = roll.is_some();
            if f.sc.settings.wb_mode != WbMode::Custom {
                f.apply_wb_mode();
            }
            self.mark_changed(i);
            self.save_frame(i);
            n += 1;
        }
        if let Some(r) = &roll
            && !r.excluded.is_empty()
        {
            self.toast(
                format!(
                    "Roll: excluded outlier frames from the roll balance: {}",
                    r.excluded.join(", ")
                ),
                false,
            );
        }
        if n > 0 && !auto {
            self.toast(format!("Converted {n} frame(s)"), false);
        } else if n > 0 && roll.is_some() {
            self.toast(format!("Balanced {n} frames as a roll"), false);
        }
        self.editor.invalidate();
        self.flush_waiting_exports();
    }

    pub(super) fn poll_jobs(&mut self) {
        while let Ok(r) = self.jobs.rx.try_recv() {
            match r {
                JobResult::ExposureVariance { items, spread } => {
                    // From a roll that has since closed.
                    if items.iter().all(|it| self.index_of(&it.path).is_none()) {
                        continue;
                    }
                    self.auto.progress.finish(items.len());
                    if let Some(items) = self.auto_exposure_variance(items, spread) {
                        self.exposure_prompt = Some((items, spread));
                    }
                }
                JobResult::RollSummary {
                    dir,
                    exists,
                    info,
                    count,
                    edited,
                } => self.roll.set_summary(&dir, exists, info, count, edited),
                JobResult::RollCover { dir, frames } => {
                    let ctx = self.jobs.ctx().clone();
                    self.roll.set_frames(&ctx, &dir, frames);
                }
                JobResult::Thumb { path, thumb } => {
                    let (Some(i), Some(thumb)) = (self.index_of(&path), thumb) else {
                        continue;
                    };
                    if self.frames[i].thumb_src.is_none() {
                        self.auto_source(i, &thumb);
                        self.frames[i].thumb_src = Some(thumb);
                        self.frames[i].thumb_dirty = true;
                    }
                }
                JobResult::Proxy { path, result } => {
                    let Some(i) = self.index_of(&path) else {
                        continue;
                    };
                    match result {
                        Ok((p, thumb)) => {
                            self.auto_source(i, &p);
                            // A cached thumbnail that arrived first is the same image.
                            if self.frames[i].thumb_src.is_none() {
                                self.frames[i].thumb_src = Some(thumb);
                                self.frames[i].thumb_dirty = true;
                            }
                            self.frames[i].proxy = ProxyState::Ready(p);
                            self.auto_queue(i);
                        }
                        Err(e) => {
                            self.frames[i].proxy = ProxyState::Failed(e);
                            self.read_failed(self.frames[i].name.clone());
                        }
                    }
                }
                JobResult::Editor { path, result } => {
                    if self.editor.path.as_ref() == Some(&path) {
                        match result {
                            Ok(src) => {
                                if let Some(i) = self.index_of(&path) {
                                    self.auto_source(i, &src);
                                }
                                self.editor.image = ProxyState::Ready(src);
                                self.editor.invalidate();
                            }
                            Err(e) => {
                                self.editor.image = ProxyState::Failed(e.clone());
                                self.toast(e, true);
                            }
                        }
                    }
                }
                JobResult::Converted {
                    frames,
                    roll,
                    errors,
                    auto,
                } => {
                    self.on_converted(frames, roll, errors, auto);
                }
                JobResult::Exported { path, result } => {
                    self.export_progress.finish(1);
                    if let Some(i) = self.index_of(&path) {
                        self.frames[i].exporting = false;
                    }
                    match result {
                        Ok(p) => {
                            if !self.export_progress.running() {
                                let n = self.export_progress.total;
                                let dir = p.parent().unwrap_or(&p).display().to_string();
                                let msg = format!(
                                    "Exported {n} positive cop{} to {dir}",
                                    if n == 1 { "y" } else { "ies" },
                                );
                                self.toast(msg, false);
                                if let Some(t) = self.toasts.last_mut() {
                                    t.reveal = Some(p);
                                    t.until += 4.0;
                                }
                            }
                        }
                        Err(e) => self.toast(format!("Export failed: {e}"), true),
                    }
                }
                JobResult::ContactSheet(r) => match r {
                    Ok(p) => self.toast(format!("Saved contact sheet: {}", p.display()), false),
                    Err(e) => self.toast(format!("Contact sheet failed: {e}"), true),
                },
                JobResult::Message(m) => self.toast(m, true),
                JobResult::Scan(id, ev) => {
                    // A worker the panel let go of may still have events queued.
                    if self.scan.worker_id() == Some(id) {
                        let ctx = self.jobs.ctx().clone();
                        self.on_scan_event(&ctx, ev);
                    }
                }
            }
        }
    }

    /// Render a few dirty thumbnails per frame.
    fn render_thumbs(&mut self, ctx: &egui::Context) {
        let mut budget = 4;
        for f in self.frames.iter_mut() {
            if budget == 0 {
                ctx.request_repaint();
                break;
            }
            if !f.thumb_dirty {
                continue;
            }
            let Some(src) = &f.thumb_src else { continue };
            f.thumb_dirty = false;
            budget -= 1;
            let s = &f.sc.settings;
            let base = f.base_for(src);
            let neg = pipeline::prepare_negative(src, s, base);
            let levels = pipeline::levels_for(s, f.sc.analysis.as_ref(), f.sc.roll.as_ref());
            let r = Renderer::new(s, levels.as_ref(), OutputSpace::Srgb);
            let px = r.render(&neg, 0.0);
            f.thumb_neg = None;
            let img = to_color_image(&px, neg.width, neg.height);
            match &mut f.thumb {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => {
                    f.thumb = Some(ctx.load_texture(
                        format!("thumb-{}", f.path.display()),
                        img,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
        }
    }

    pub fn open_editor(&mut self, i: usize) {
        self.active = Some(i);
        if !self.selected.contains(&i) {
            self.selected.clear();
            self.selected.insert(i);
        }
        let path = self.frames[i].path.clone();
        if self.editor.path.as_ref() != Some(&path) {
            self.editor.load(&path, self.frames[i].sc.settings.clone());
            self.load_editor_image(i);
        } else if self.editor.load_error().is_some() {
            // It failed last time (a network folder that was away, say): try again.
            self.load_editor_image(i);
        }
        self.request_proxy(i);
        self.view = View::Editor;
    }

    /// Decode frame `i`'s editor preview in the background.
    pub fn load_editor_image(&mut self, i: usize) {
        self.editor.image = ProxyState::Loading;
        let p = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let result = jobs::load_editor(&p)
                .map(Arc::new)
                .map_err(|e| format!("{e:#}"));
            JobResult::Editor { path: p, result }
        });
    }

    pub fn choose_folder(&mut self) {
        let start = self
            .folder
            .clone()
            .or_else(|| self.defaults.last_folder.clone());
        if let Some(p) = picker::pick_folder(start.as_deref(), Some("Open")) {
            self.open_folder(&p);
        }
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        use widgets::theme;
        let now = self.time;
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -96.0])
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let n = self.toasts.len();
                    let mut reveal = None;
                    for t in self.toasts.iter().skip(n.saturating_sub(3)) {
                        egui::Frame::new()
                            .fill(theme::SURFACE)
                            .stroke(egui::Stroke::new(1.0, theme::LINE))
                            .corner_radius(16.0)
                            .inner_margin(egui::Margin::symmetric(14, 7))
                            .shadow(ui.visuals().popup_shadow)
                            .show(ui, |ui| {
                                // A max width makes the Area reserve it all and
                                // pushes short toasts off centre; only long ones
                                // need it, to wrap.
                                if t.text.len() > 60 {
                                    ui.set_max_width(520.0);
                                }
                                ui.horizontal(|ui| {
                                    if t.error {
                                        let (r, _) = ui.allocate_exact_size(
                                            egui::vec2(8.0, 8.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(r.center(), 3.5, theme::ERR);
                                    }
                                    let label = egui::Label::new(
                                        egui::RichText::new(&t.text).color(theme::TEXT),
                                    );
                                    ui.add(if t.text.len() > 60 {
                                        label.wrap()
                                    } else {
                                        label.extend()
                                    });
                                    if let Some(p) = &t.reveal {
                                        let label = if cfg!(target_os = "macos") {
                                            "Show in Finder"
                                        } else {
                                            "Show"
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(label).color(theme::ACCENT),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            reveal = Some(p.clone());
                                        }
                                    }
                                });
                            });
                    }
                    if let Some(p) = reveal {
                        picker::reveal(&p);
                    }
                });
            });
    }
}

pub fn to_color_image(px: &[[f32; 3]], w: usize, h: usize) -> egui::ColorImage {
    let mut rgb = Vec::with_capacity(px.len() * 3);
    for p in px {
        for v in p {
            rgb.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
    }
    egui::ColorImage::from_rgb([w, h], &rgb)
}

impl eframe::App for NlpApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.time = ctx.input(|i| i.time);
        // Drag & drop of a folder or image files anywhere in the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.first() {
            if first.is_dir() {
                let d = first.clone();
                self.open_folder(&d);
            } else {
                self.open_files(dropped);
            }
        }
        self.poll_jobs();
        self.pump_proxies();
        self.auto_tick();
        self.render_thumbs(ctx);
        self.render_negative_thumbs(ctx);
        self.autosave();
        if self.jobs.busy() > 0 || self.auto.queued_since.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        match self.screen() {
            Screen::Welcome => {
                self.open_shortcut(&ctx);
                self.welcome_ui(ui);
            }
            Screen::Projects => {
                self.open_shortcut(&ctx);
                self.projects_ui(ui);
            }
            Screen::Roll => self.folder_ui(ui),
            Screen::Editor => self.editor_ui(ui),
        }
        self.toasts_ui(&ctx);
        self.export_dialog(&ctx);
        self.convert_dialog_ui(&ctx);
        self.roll_dialog_ui(&ctx);
        self.exposure_prompt_ui(&ctx);
        self.shortcuts_ui(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_all();
            sidecar::flush();
        }
    }
}

pub fn run(open: Option<PathBuf>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 940.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("NLP Studio")
            .with_app_id("nlp-studio"),
        ..Default::default()
    };
    eframe::run_native(
        "NLP Studio",
        options,
        Box::new(move |cc| Ok(Box::new(NlpApp::new(cc, open)))),
    )
}


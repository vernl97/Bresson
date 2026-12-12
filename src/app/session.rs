//! Opening files and folders, the app's frame list, and saving frames.

use std::path::{Path, PathBuf};

use super::frame::{Frame, ProxyState, View};
use super::jobs::{self};
use super::{NlpApp, auto, editor, picker};
use crate::engine::decode::{self};
use crate::engine::sidecar::{self, Sidecar};

impl NlpApp {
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
    pub(super) fn new_frame(&self, path: PathBuf) -> Frame {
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
            thumb_rendering: false,
            dirty_since: None,
            exporting: false,
            source_auto,
            auto,
            thumb_neg: None,
            thumb_neg_rendering: false,
            convert_ticket: None,
        }
    }

    pub(super) fn load_frames(&mut self, files: Vec<PathBuf>, dir: &Path) {
        self.save_all();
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

    pub(super) fn autosave(&mut self) {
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

    pub fn choose_folder(&mut self) {
        let start = self
            .folder
            .clone()
            .or_else(|| self.defaults.last_folder.clone());
        if let Some(p) = picker::pick_folder(start.as_deref(), Some("Open")) {
            self.open_folder(&p);
        }
    }
}

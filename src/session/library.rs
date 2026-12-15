//! Opening files and folders, the session's frame list, and saving frames.

use std::path::{Path, PathBuf};

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self};
use super::types::{AutoConvert, Frame, GridFilter, ProxyState, View};
use crate::engine::decode;
use crate::engine::settings::{FilmBase, Source};
use crate::engine::sidecar::{self, Sidecar};

impl Session {
    pub fn open_folder(&mut self, dir: &Path) {
        let files = jobs::folder_scans(dir);
        self.load_frames(files, dir);
        self.single_mode = false;
        self.defaults.last_folder = Some(dir.to_path_buf());
        sidecar::remember_project(&mut self.defaults, dir);
        self.save_defaults();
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
            self.open_editor(0, false);
        }
    }

    /// A dragged-and-dropped folder or set of files: the first path decides.
    pub fn open_dropped(&mut self, dropped: Vec<PathBuf>) {
        if let Some(first) = dropped.first() {
            if first.is_dir() {
                let dir = first.clone();
                self.open_folder(&dir);
            } else {
                self.open_files(dropped);
            }
        }
    }

    /// A frame for `path` in the open roll: its sidecar, or new settings with
    /// the roll's film details.
    pub fn new_frame(&self, path: PathBuf) -> Frame {
        let loaded = sidecar::load(&path);
        self.frame_from_loaded(path, loaded)
    }

    fn frame_from_loaded(&self, path: PathBuf, loaded: Option<Sidecar>) -> Frame {
        let source_auto = loaded.is_none();
        let mut sc = loaded.unwrap_or_else(|| Sidecar {
            settings: self.defaults.settings.clone(),
            metadata: self
                .roll
                .info
                .as_ref()
                .map(|r| r.metadata.clone())
                .unwrap_or_default(),
            ..Default::default()
        });
        if decode::is_raw(&path) || sc.analysis.is_some() {
        } else if source_auto {
            // Bitmap scans: Lightroom WB must not be applied; mirror that default.
            sc.settings.film_base = FilmBase::Off;
            sc.settings.source = Source::TifScan;
        }
        // Not converted when the folder opened: cropped and converted by
        // itself until the user converts it by hand.
        let auto = if sc.is_converted() {
            AutoConvert::Off
        } else {
            AutoConvert::On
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
            thumb_dirty: true,
            thumb_rendering: false,
            dirty_since: None,
            exporting: false,
            source_auto,
            auto,
            thumb_neg_ready: false,
            thumb_neg_rendering: false,
            thumb_id: None,
            thumb_neg_id: None,
            convert_ticket: None,
        }
    }

    pub fn load_frames(&mut self, files: Vec<PathBuf>, dir: &Path) {
        self.save_all();
        // Exports still waiting for their conversion go with the old frames;
        // count them out so the progress bar ends.
        let dropped = self.auto.export_waiting.len();
        if dropped > 0 {
            let paths: Vec<PathBuf> = self
                .auto
                .export_waiting
                .iter()
                .map(|(p, _, _)| p.clone())
                .collect();
            self.export_progress.finish(dropped);
            self.fail_share_sources(&paths, "Export cancelled");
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
        self.filter = GridFilter::All;
        // Sidecar loads see queued writes in memory, so the UI never waits
        // for the background writer while switching rolls.
        jobs::set_network_folder(dir);
        let _ = std::fs::create_dir_all(dir.join("NLP"));
        self.roll.info = sidecar::load_roll_info(dir);
        self.roll.banner = None;
        self.roll.summaries.clear();
        // Load sidecars in parallel (preserving file order): rolls on network
        // shares otherwise pay one round trip per frame before the grid shows.
        use rayon::prelude::*;
        let loaded: Vec<(PathBuf, Option<Sidecar>)> = files
            .into_par_iter()
            .map(|path| {
                let sc = sidecar::load(&path);
                (path, sc)
            })
            .collect();
        self.frames = loaded
            .into_iter()
            .map(|(path, sc)| self.frame_from_loaded(path, sc))
            .collect();
        self.rebuild_path_index();
        self.thumbs_requested.clear();
        self.recompute_work();
        self.folder = Some(dir.to_path_buf());
        self.selected.clear();
        self.active = None;
        self.anchor = None;
        self.view = View::Folder;
        self.editor_path = None;
        self.editor_committed = None;
        self.edit_tx = None;
        self.editor_image = ProxyState::NotLoaded;
        self.images.clear();
        self.covers.clear();
        self.auto = Default::default();
        self.history = Default::default();
        // The old roll's images and editor belong to the frames just dropped.
        self.push_event(SessionEvent::ClearAllFrameTextures);
        self.push_event(SessionEvent::ClearAllRollCovers);
        self.push_event(SessionEvent::ResetGridForRoll);
        self.push_event(SessionEvent::EditorClosed { reset: true });
        self.pump_proxies(&[]);
    }

    /// Save and close the open folder, then show the Projects (rolls) list.
    pub fn close_to_projects(&mut self) {
        self.save_all();
        // Exports waiting for their conversion go with the roll; count them
        // out so the progress bar ends, as `load_frames` does.
        let dropped = self.auto.export_waiting.len();
        if dropped > 0 {
            let paths: Vec<PathBuf> = self
                .auto
                .export_waiting
                .iter()
                .map(|(p, _, _)| p.clone())
                .collect();
            self.export_progress.finish(dropped);
            self.fail_share_sources(&paths, "Roll closed");
        }
        self.frames.clear();
        self.path_index.clear();
        self.thumbs_requested.clear();
        self.recompute_work();
        self.selected.clear();
        self.active = None;
        self.anchor = None;
        self.single_mode = false;
        self.editor_path = None;
        self.editor_committed = None;
        self.edit_tx = None;
        self.editor_image = ProxyState::NotLoaded;
        self.images.clear();
        self.covers.clear();
        // No dangling undo/auto state points at the closed roll's frames.
        self.history = Default::default();
        self.auto = Default::default();
        self.push_event(SessionEvent::ClearAllFrameTextures);
        self.push_event(SessionEvent::EditorClosed { reset: true });
        self.show_projects();
    }

    pub(crate) fn rebuild_path_index(&mut self) {
        self.path_index.clear();
        self.path_index.reserve(self.frames.len());
        for (i, f) in self.frames.iter().enumerate() {
            self.path_index.entry(f.path.clone()).or_insert(i);
        }
    }

    pub fn index_of(&self, p: &Path) -> Option<usize> {
        if let Some(&i) = self.path_index.get(p)
            && self.frames.get(i).is_some_and(|f| f.path == p)
        {
            return Some(i);
        }
        self.frames.iter().position(|f| f.path == p)
    }

    pub fn mark_changed(&mut self, i: usize) {
        self.mark_frame_dirty(i);
        self.set_thumb_dirty(i);
    }

    pub fn save_frame(&mut self, i: usize) {
        let was_dirty = self.frames[i].dirty_since.take().is_some();
        let err = sidecar::save_queued(&self.frames[i].path, &self.frames[i].sc)
            .err()
            .map(|e| format!("Could not save settings for {}: {e:#}", self.frames[i].name));
        if let Some(msg) = err {
            self.toast(msg, true);
        }
        // Clearing the dirty mark changes what a snapshot reports, and
        // autosave clears it without emitting an event. Saving a clean frame
        // changes nothing, so it must not bump again.
        if was_dirty {
            self.work.dirty = self.work.dirty.saturating_sub(1);
            self.bump_revision();
        }
    }

    /// Save the given frames together: one queue lock, one revision bump.
    pub fn save_indices(&mut self, idx: &[usize]) {
        if idx.is_empty() {
            return;
        }
        let mut err = None;
        {
            let mut entries: Vec<(&Path, &Sidecar)> = Vec::with_capacity(idx.len());
            for &i in idx {
                if let Some(f) = self.frames.get(i) {
                    entries.push((f.path.as_path(), &f.sc));
                }
            }
            if entries.is_empty() {
                return;
            }
            if let Err(e) = sidecar::save_queued_many(&entries) {
                let name = entries[0].0.display();
                err = Some(format!("Could not save settings for {name}: {e:#}"));
            }
        }
        if let Some(msg) = err {
            self.toast(msg, true);
        }
        let mut cleared = 0;
        for &i in idx {
            if let Some(f) = self.frames.get_mut(i)
                && f.dirty_since.take().is_some()
            {
                cleared += 1;
            }
        }
        if cleared > 0 {
            self.work.dirty = self.work.dirty.saturating_sub(cleared);
            self.bump_revision();
        }
    }

    pub fn save_all(&mut self) {
        self.ensure_work();
        if self.work.dirty == 0 {
            return;
        }
        let idx: Vec<usize> = self
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.dirty_since.is_some())
            .map(|(i, _)| i)
            .collect();
        self.save_indices(&idx);
    }

    pub fn autosave(&mut self) {
        for msg in sidecar::take_save_errors() {
            self.toast(msg, true);
        }
        self.ensure_work();
        if self.work.dirty == 0 {
            return;
        }
        let now = self.time;
        let idx: Vec<usize> = self
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.dirty_since.is_some_and(|t| now - t > 0.8))
            .map(|(i, _)| i)
            .collect();
        self.save_indices(&idx);
    }

    /// The source most of the roll's frames use.
    pub fn main_source(&self) -> Option<Source> {
        Source::ALL
            .iter()
            .copied()
            .max_by_key(|&s| {
                self.frames
                    .iter()
                    .filter(|f| f.sc.settings.source == s)
                    .count()
            })
            .filter(|_| !self.frames.is_empty())
    }

    /// How many frames use each scan source, most common first.
    pub fn source_counts(&self) -> Vec<(Source, usize)> {
        let mut counts: Vec<(Source, usize)> = Source::ALL
            .iter()
            .map(|&s| {
                (
                    s,
                    self.frames
                        .iter()
                        .filter(|f| f.sc.settings.source == s)
                        .count(),
                )
            })
            .filter(|c| c.1 > 0)
            .collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1));
        counts
    }

    /// Display name for the open roll: `roll.json`'s name, or its folder's basename.
    pub fn roll_display_name(&self) -> Option<String> {
        self.folder
            .as_deref()
            .map(|dir| super::roll::roll_name(dir, self.roll.info.as_ref()))
            .or_else(|| {
                self.roll
                    .info
                    .as_ref()
                    .map(|r| r.name.clone())
                    .filter(|n| !n.trim().is_empty())
            })
    }
}

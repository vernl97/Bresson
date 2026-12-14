//! Exporting frames: the dialog hook and the export jobs on the pool.

use std::path::{Path, PathBuf};

use super::Session;
use super::events::SessionEvent;
use super::jobs::JobResult;
use super::types::ShareBatch;
use crate::engine::settings::ExportSettings;

/// Full-resolution exports the session runs at once. Each export decodes the
/// scan and holds the render (source, working buffer and output) at peak,
/// some 2-3 GB; three keeps that well inside a 16 GB Mac, while more would
/// swap and finish the whole roll slower than running fewer at a time.
const EXPORT_JOBS: usize = 3;

impl Session {
    pub fn open_export_dialog(&mut self, targets: Vec<usize>) {
        if targets.is_empty() {
            return;
        }
        self.export_targets = Some(targets);
    }

    /// Export frames `idx`. Unconverted frames are converted first and
    /// exported when their analysis arrives. Returns the source paths of the
    /// frames this call started.
    fn export_with_settings(&mut self, idx: Vec<usize>, ex: ExportSettings) -> Vec<PathBuf> {
        let items: Vec<_> = idx
            .iter()
            .map(|&i| (self.frames[i].path.as_path(), &self.frames[i].sc.metadata))
            .collect();
        let targets = crate::engine::export::batch_paths(&items, &ex);
        let mut n = 0;
        let mut unconverted = Vec::new();
        let mut started = Vec::new();
        for (i, target) in idx.into_iter().zip(targets) {
            let f = &mut self.frames[i];
            if f.exporting {
                continue;
            }
            f.exporting = true;
            n += 1;
            started.push(f.path.clone());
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
        started
    }

    /// Close the dialog and start the chosen exports.
    pub fn confirm_export(&mut self, targets: Vec<usize>, ex: ExportSettings) {
        self.export_targets = None;
        for &t in &targets {
            self.save_frame(t);
        }
        self.export_with_settings(targets, ex);
    }

    /// Export frames to a temporary folder for a macOS share service. The
    /// finished file paths come back as [`SessionEvent::ShareExported`];
    /// unlike a regular export, no completion toast is shown.
    pub fn share_export(&mut self, targets: Vec<usize>, ex: ExportSettings) {
        if targets.is_empty() {
            return;
        }
        if self.share.is_some() {
            self.push_event(SessionEvent::ShareExported {
                paths: Vec::new(),
                error: Some("A share export is already running".into()),
            });
            return;
        }
        let started = self.export_with_settings(targets, ex);
        if started.is_empty() {
            let error = "The selected frames are already exporting".to_string();
            self.toast(format!("Export failed: {error}"), true);
            self.push_event(SessionEvent::ShareExported {
                paths: Vec::new(),
                error: Some(error),
            });
            return;
        }
        self.share = Some(ShareBatch {
            sources: started,
            ..Default::default()
        });
    }

    /// Fail the share frames among `paths` that will not export after all
    /// (a cancelled conversion, a closed roll).
    pub fn fail_share_sources(&mut self, paths: &[PathBuf], message: &str) {
        let error: Result<PathBuf, String> = Err(message.into());
        for path in paths {
            self.finish_share_frame(path, &error);
        }
    }

    /// Fold one finished export into the active share batch. Returns `true`
    /// when the result belonged to that batch (so its toast is suppressed).
    pub fn finish_share_frame(&mut self, path: &Path, result: &Result<PathBuf, String>) -> bool {
        let Some(batch) = self.share.as_mut() else {
            return false;
        };
        let Some(pos) = batch.sources.iter().position(|p| p == path) else {
            return false;
        };
        batch.sources.swap_remove(pos);
        match result {
            Ok(out) => batch.paths.push(out.clone()),
            Err(e) => {
                if batch.error.is_none() {
                    batch.error = Some(e.clone());
                }
            }
        }
        let done = batch.sources.is_empty();
        if done {
            let batch = self.share.take().expect("share batch is set");
            let error = batch.error.or_else(|| {
                batch
                    .paths
                    .is_empty()
                    .then(|| "No files were written".into())
            });
            self.push_event(SessionEvent::ShareExported {
                paths: batch.paths,
                error,
            });
        }
        true
    }

    /// Queue an export of frame `i`; the pool takes on up to [`EXPORT_JOBS`]
    /// of them at a time so a whole roll doesn't peak the memory at once.
    pub fn spawn_export(&mut self, i: usize, target: PathBuf, ex: ExportSettings) {
        let path = self.frames[i].path.clone();
        self.export_queue.push_back((path, target, ex));
        self.pump_exports();
    }

    /// Start queued exports while the pool has room for them. Called when an
    /// export is queued and every frame, so the queue keeps draining.
    pub fn pump_exports(&mut self) {
        while self.exports_running < EXPORT_JOBS {
            let Some((path, target, ex)) = self.export_queue.pop_front() else {
                break;
            };
            let Some(i) = self.index_of(&path) else {
                // The frame left with its roll: count the export out.
                self.export_progress.finish(1);
                let error: Result<PathBuf, String> = Err("Frame left the roll".into());
                self.finish_share_frame(&path, &error);
                continue;
            };
            let f = &self.frames[i];
            let (s, a, roll, meta) = (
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
            self.exports_running += 1;
        }
    }

    /// Persist the session's defaults (presets, export settings, projects).
    pub fn save_defaults(&self) {
        match &self.config_dir {
            Some(dir) => {
                let _ = crate::engine::sidecar::save_defaults_to(dir, &self.defaults);
            }
            None => {
                let _ = crate::engine::sidecar::save_defaults(&self.defaults);
            }
        }
    }
}

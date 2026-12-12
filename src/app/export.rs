//! Exporting frames: the dialog hook and the export jobs on the pool.

use std::path::PathBuf;

use super::NlpApp;
use super::jobs::JobResult;
use crate::engine::settings::ExportSettings;

impl NlpApp {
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
}

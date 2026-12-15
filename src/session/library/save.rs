use std::path::Path;

use crate::engine::settings::Source;
use crate::engine::sidecar::{self, Sidecar};
use crate::session::Session;

impl Session {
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

    /// Display name for the open roll: `roll.json`'s name, or its folder's basename.
    pub fn roll_display_name(&self) -> Option<String> {
        self.folder
            .as_deref()
            .map(|dir| crate::session::roll::roll_name(dir, self.roll.info.as_ref()))
            .or_else(|| {
                self.roll
                    .info
                    .as_ref()
                    .map(|r| r.name.clone())
                    .filter(|n| !n.trim().is_empty())
            })
    }
}

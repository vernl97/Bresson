use std::sync::Arc;

use crate::engine::decode::SourceImage;
use crate::engine::sidecar;

use super::types::{ProxyState, Screen, Toast};
use super::{Action, Session, SessionEvent};

impl Session {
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
        if let Some(path) = &self.editor_path {
            debug_assert!(
                self.index_of(path).is_some(),
                "editor_path {} is not among the {} live frames",
                path.display(),
                self.frames.len()
            );
        }
    }

    pub fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    /// Drop toasts whose deadline has passed.
    pub fn prune_toasts(&mut self) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.until > self.time);
        self.toasts.len() != before
    }

    /// Advance background orchestration: drain finished jobs, pump proxy/export
    /// queues, run auto-conversion, schedule dirty thumbnails, and autosave.
    pub fn tick(&mut self, visible_frames: &[usize], negatives_shown: bool) {
        let events_before = self.events.len();
        let toasts_changed = self.prune_toasts();
        self.ensure_work();
        self.poll_jobs();
        self.pump_thumbs(visible_frames);
        self.pump_proxies(visible_frames);
        self.pump_exports();
        self.auto_tick(visible_frames);
        self.render_thumbs();
        self.render_negative_thumbs(negatives_shown);
        self.autosave();
        if self.events.len() > events_before || self.needs_repaint() || toasts_changed {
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
    pub fn editor_source(&self) -> Option<&Arc<SourceImage>> {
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
        if self.view == super::View::Editor {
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

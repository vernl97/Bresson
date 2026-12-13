//! Editor session plumbing: which frame is open, applying and tracking edits,
//! leaving, and moving between frames.

use std::sync::Arc;

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self, JobResult};
use super::types::{EditSection, ProxyState, View, rotate_insets};
use crate::engine::settings::{ImageType, Settings, WbMode};
use crate::engine::sidecar::Flag;

impl Session {
    /// The frame the editor shows, if it is one of the session's frames.
    pub fn editor_index(&self) -> Option<usize> {
        self.editor_path.as_ref().and_then(|p| self.index_of(p))
    }

    /// Open frame `i` in the editor, loading its preview when the frame
    /// changes or a previous load failed.
    pub fn open_editor(&mut self, i: usize, retry_if_failed: bool) {
        self.active = Some(i);
        if !self.selected.contains(&i) {
            self.selected.clear();
            self.selected.insert(i);
        }
        let path = self.frames[i].path.clone();
        if self.editor_path.as_ref() != Some(&path) {
            self.editor_path = Some(path.clone());
            self.editor_committed = Some(self.frames[i].sc.settings.clone());
            self.load_editor_image(i);
            self.push_event(SessionEvent::EditorOpened {
                path,
                retry_load: false,
            });
        } else if retry_if_failed {
            // It failed last time (a network folder that was away, say): try again.
            self.load_editor_image(i);
            self.push_event(SessionEvent::EditorOpened {
                path,
                retry_load: true,
            });
        }
        self.request_proxy(i);
        self.view = View::Editor;
    }

    /// Decode frame `i`'s editor preview in the background.
    fn load_editor_image(&mut self, i: usize) {
        self.editor_image = ProxyState::Loading;
        let p = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let result = jobs::load_editor(&p)
                .map(Arc::new)
                .map_err(|e| format!("{e:#}"));
            JobResult::Editor { path: p, result }
        });
    }

    /// Commit a settings change made in the editor. Returns whether the
    /// settings changed; the caller marks the preview dirty.
    pub fn apply_editor_change(&mut self, i: usize, before: &Settings, s: Settings) -> bool {
        if s == *before {
            return false;
        }
        let wb_changed = s.wb_mode != before.wb_mode;
        self.frames[i].sc.settings = s;
        if wb_changed {
            self.frames[i].apply_wb_mode();
        }
        self.mark_changed(i);
        let path = self.frames[i].path.clone();
        if let Some((p, last)) = self.last_edit.take()
            && p != path
        {
            self.prev_edit = Some(last);
        }
        self.last_edit = Some((path, self.frames[i].sc.settings.clone()));
        true
    }

    /// Record one undo step when an edit gesture ends.
    pub fn track_editor_history(&mut self, i: usize, pointer_down: bool) {
        if pointer_down {
            return;
        }
        let cur = &self.frames[i].sc.settings;
        match &self.editor_committed {
            Some(c) if c != cur => {
                let step = vec![(self.frames[i].path.clone(), c.clone())];
                self.editor_committed = Some(cur.clone());
                self.history.push(step);
            }
            None => self.editor_committed = Some(cur.clone()),
            _ => {}
        }
    }

    /// Begin an interactive edit transaction on frame `i` (e.g. slider drag
    /// start or modal edit). Captures the baseline settings so subsequent
    /// [`Self::preview_edit`] calls update live without recording history, and
    /// [`Self::commit_edit`] records a single undo step.
    pub fn begin_edit(&mut self, i: usize) {
        if let Some(f) = self.frames.get(i) {
            self.edit_tx = Some((f.path.clone(), f.sc.settings.clone()));
        }
    }

    /// Apply a live preview settings update during an edit gesture without
    /// pushing an undo step. Returns whether the settings changed.
    pub fn preview_edit(&mut self, i: usize, s: Settings) -> bool {
        let Some(f) = self.frames.get(i) else {
            return false;
        };
        let before = f.sc.settings.clone();
        self.apply_editor_change(i, &before, s)
    }

    /// Commit an edit on frame `i` and record a single undo step from the
    /// active transaction baseline (or `editor_committed` / current settings).
    /// Returns whether the frame changed.
    pub fn commit_edit(&mut self, i: usize, s: Settings) -> bool {
        let Some(f) = self.frames.get(i) else {
            return false;
        };
        let path = f.path.clone();
        let baseline = self
            .edit_tx
            .take()
            .filter(|(p, _)| *p == path)
            .map(|(_, b)| b)
            .or_else(|| {
                (self.editor_path.as_ref() == Some(&path))
                    .then(|| self.editor_committed.clone())
                    .flatten()
            })
            .unwrap_or_else(|| f.sc.settings.clone());
        let changed = self.apply_editor_change(i, &f.sc.settings.clone(), s);
        let cur = self.frames[i].sc.settings.clone();
        if baseline != cur {
            self.history.push(vec![(path.clone(), baseline)]);
            if self.editor_path.as_ref() == Some(&path) {
                self.editor_committed = Some(cur);
            }
            self.push_event(SessionEvent::InvalidateEditor);
            true
        } else {
            changed
        }
    }

    /// Cancel an active edit transaction, restoring the baseline settings.
    pub fn cancel_edit(&mut self) {
        let Some((path, baseline)) = self.edit_tx.take() else {
            return;
        };
        if let Some(i) = self.index_of(&path) {
            self.frames[i].sc.settings = baseline.clone();
            self.mark_changed(i);
            if self.editor_path.as_ref() == Some(&path) {
                self.editor_committed = Some(baseline);
            }
            self.push_event(SessionEvent::InvalidateEditor);
        }
    }

    /// Save the open editor frame and return to the folder (or, for a lone
    /// image, to the welcome screen).
    pub fn leave_editor(&mut self) {
        self.edit_tx = None;
        if let Some(i) = self.editor_index() {
            self.save_frame(i);
        }
        self.view = View::Folder;
        if self.single_mode {
            // Lone image: return to the welcome screen.
            self.save_all();
            self.frames.clear();
            self.selected.clear();
            self.active = None;
            self.anchor = None;
            self.single_mode = false;
            self.editor_path = None;
            self.editor_committed = None;
            self.editor_image = ProxyState::NotLoaded;
            self.images.clear();
            self.covers.clear();
            self.push_event(SessionEvent::ClearAllFrameTextures);
            self.push_event(SessionEvent::EditorClosed { reset: true });
        } else {
            self.push_event(SessionEvent::EditorClosed { reset: false });
        }
    }

    /// Previous / next frame, wrapping around, through every frame in the
    /// folder (converted or not).
    pub fn goto_frame(&mut self, i: usize, delta: isize) {
        let n = self.frames.len() as isize;
        if n < 2 {
            return;
        }
        let j = (i as isize + delta.signum()).rem_euclid(n);
        self.save_frame(i);
        self.selected.clear();
        self.selected.insert(j as usize);
        self.open_editor(j as usize, false);
    }

    /// Recompute Temp / Tint for `s`'s WB mode on this frame: stored values
    /// only carry over for Custom WB, as when the plugin applies saved settings.
    pub fn refresh_wb(&self, i: usize, s: &mut Settings) {
        if s.wb_mode == WbMode::Custom {
            return;
        }
        (s.wb_temp, s.wb_tint) = self.frames[i].wb_values(s).unwrap_or((0.0, 0.0));
    }

    /// `resetSettings`: back to the positive, B+W or colour defaults,
    /// keeping the frame's source fields and engine preset.
    pub fn reset_edits(&self, i: usize, s: &mut Settings) {
        let keep = s.clone();
        *s = Settings::default();
        s.keep_frame_fields(&keep);
        if s.image_type == ImageType::Positive {
            s.apply_positive_defaults();
        } else if s.is_monochrome() {
            s.apply_mono_defaults();
        }
        self.refresh_wb(i, s);
    }

    /// The frame as converted, before any slider edit: every adjustment
    /// section back at its default, geometry and source kept. What
    /// Before and Split compare against.
    pub fn baseline_settings(&self, i: usize, s: &Settings) -> Settings {
        let mut reference = s.clone();
        self.reset_edits(i, &mut reference);
        let mut b = s.clone();
        for sec in [
            EditSection::Tone,
            EditSection::WhiteBalance,
            EditSection::PrintCharacter,
            EditSection::Colour,
        ] {
            sec.reset(&mut b, &reference);
        }
        b
    }

    /// Mirror frame `i` horizontally, keeping the crop on the picture.
    pub fn flip_frame_horizontal(&mut self, i: usize) {
        let s = &mut self.frames[i].sc.settings;
        s.flip_h = !s.flip_h;
        s.crop = [s.crop[2], s.crop[1], s.crop[0], s.crop[3]];
        self.mark_changed(i);
    }

    /// Rotate frame `i` a quarter turn, carrying the crop insets along.
    pub fn rotate_frame(&mut self, i: usize, clockwise: bool) {
        let s = &mut self.frames[i].sc.settings;
        s.rotation = (s.rotation + if clockwise { 1 } else { 3 }) % 4;
        s.crop = rotate_insets(s.crop, clockwise);
        self.mark_changed(i);
    }

    /// Flag a frame and say so in a toast.
    pub fn flag_frame_with_toast(&mut self, i: usize, flag: Flag) {
        self.set_flag(&[i], flag);
        let what = match flag {
            Flag::Pick => "Picked",
            Flag::Reject => "Rejected",
            Flag::None => "Unflagged",
        };
        self.toast(format!("{what} {}", self.frames[i].name), false);
    }

    /// The frame's film details changed: dirty it, and select the matched
    /// film's crosstalk matrix when one applies.
    pub fn on_frame_metadata_changed(&mut self, i: usize) {
        self.frames[i].dirty_since = Some(self.time);
        let id =
            crate::engine::presets::crosstalk_id_for_stock(&self.frames[i].sc.metadata.film_stock);
        if let Some(id) = id
            && self.frames[i].sc.settings.crosstalk != id
        {
            self.frames[i].sc.settings.crosstalk = id.to_string();
            self.mark_changed(i);
            self.push_event(SessionEvent::InvalidateEditor);
        }
    }

    /// Copy frame `i`'s film details to the rest of its roll (or folder).
    pub fn apply_metadata_to_roll(&mut self, i: usize) {
        let roll = self.frames[i].sc.roll.as_ref().map(|r| r.id.clone());
        let others: Vec<usize> = (0..self.frames.len())
            .filter(|&k| k != i)
            .filter(|&k| {
                roll.is_none() || self.frames[k].sc.roll.as_ref().map(|r| &r.id) == roll.as_ref()
            })
            .collect();
        let m = self.frames[i].sc.metadata.clone();
        let crosstalk = self.frames[i].sc.settings.crosstalk.clone();
        let matched = crate::engine::presets::crosstalk_id_for_stock(&m.film_stock).is_some();
        for &k in &others {
            self.frames[k].sc.metadata = m.clone();
            self.frames[k].dirty_since = Some(self.time);
            if matched {
                self.frames[k].sc.settings.crosstalk = crosstalk.clone();
                self.frames[k].thumb_dirty = true;
            }
        }
        self.toast(
            format!("Film details copied to {} frame(s)", others.len()),
            false,
        );
    }

    /// Save frame `i`'s adjustment settings as the persisted default for new frames.
    pub fn save_as_default(&mut self, i: usize) {
        let Some(f) = self.frames.get(i) else { return };
        let mut d = f.sc.settings.clone();
        d.keep_frame_fields(&Settings {
            image_type: d.image_type,
            film_base: d.film_base,
            film_base_sample: d.film_base_sample,
            ..Settings::default()
        });
        self.defaults.settings = d;
        self.save_defaults();
        self.toast("Saved as default settings", false);
    }

    /// Apply persisted default adjustment settings to frame `i` as one undo step.
    pub fn apply_default(&mut self, i: usize) {
        let Some(f) = self.frames.get(i) else { return };
        let keep = f.sc.settings.clone();
        let mut s = self.defaults.settings.clone();
        s.keep_frame_fields(&keep);
        self.refresh_wb(i, &mut s);
        self.commit_edit(i, s);
    }

    /// Reset all adjustment edits on frame `i` as one undo step.
    pub fn reset_frame_edits(&mut self, i: usize) {
        let Some(f) = self.frames.get(i) else { return };
        let mut s = f.sc.settings.clone();
        self.reset_edits(i, &mut s);
        self.commit_edit(i, s);
    }

    /// Reset a single sidebar section on frame `i` as one undo step.
    pub fn reset_frame_section(&mut self, i: usize, section: EditSection) {
        let Some(f) = self.frames.get(i) else { return };
        let mut reference = f.sc.settings.clone();
        self.reset_edits(i, &mut reference);
        let mut s = f.sc.settings.clone();
        let wb_before = s.wb_mode;
        section.reset(&mut s, &reference);
        if s.wb_mode != wb_before {
            self.refresh_wb(i, &mut s);
        }
        self.commit_edit(i, s);
    }

    /// Replace frame `i`'s film metadata and update matched crosstalk if needed.
    pub fn update_frame_metadata(
        &mut self,
        i: usize,
        metadata: crate::engine::settings::FilmMetadata,
    ) {
        let Some(f) = self.frames.get_mut(i) else {
            return;
        };
        if f.sc.metadata == metadata {
            return;
        }
        f.sc.metadata = metadata;
        self.on_frame_metadata_changed(i);
    }
}

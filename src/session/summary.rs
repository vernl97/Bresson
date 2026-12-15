//! Building the serializable snapshots from session state.

use super::Session;
use super::preview::PreviewEngine;
use super::snapshot::{
    DefaultsSummary, EditorSnapshot, ExposurePromptSummary, FrameSummary, ProjectRow, ProxyKind,
    RollSnapshot, SectionState,
};
use super::types::{AutoConvert, EditSection, GridFilter, ProxyState, RollPass};
use crate::engine::sidecar::Flag;

fn frame_summary_of(f: &super::types::Frame) -> FrameSummary {
    FrameSummary {
        path: f.path.clone(),
        name: f.name.clone(),
        flag: f.sc.flag,
        settings: f.sc.settings.clone(),
        metadata: f.sc.metadata.clone(),
        converted: f.sc.is_converted(),
        is_roll: f.is_roll(),
        proxy: match &f.proxy {
            ProxyState::NotLoaded => ProxyKind::NotLoaded,
            ProxyState::Loading => ProxyKind::Loading,
            ProxyState::Ready(_) => ProxyKind::Ready,
            ProxyState::Failed(message) => ProxyKind::Failed {
                message: message.clone(),
            },
        },
        exporting: f.exporting,
        auto: f.auto,
        convert_pending: f.convert_ticket.is_some(),
        dirty: f.dirty_since.is_some(),
        thumb_id: f.thumb_id,
        thumb_neg_id: f.thumb_neg_id,
    }
}

impl Session {
    /// Frame `i` as a [`FrameSummary`], or `None` past the last frame.
    pub fn frame_summary(&self, i: usize) -> Option<FrameSummary> {
        self.frames.get(i).map(frame_summary_of)
    }

    /// The whole roll screen as a [`RollSnapshot`].
    pub fn roll_snapshot(&self) -> RollSnapshot {
        let mut frames = Vec::with_capacity(self.frames.len());
        let mut shown = Vec::with_capacity(self.frames.len());
        let (mut picks, mut none, mut rejected) = (0, 0, 0);
        let (mut auto_busy_frame, mut auto_pending_frame) = (false, false);
        for (i, f) in self.frames.iter().enumerate() {
            let flag = f.sc.flag;
            match flag {
                Flag::Pick => picks += 1,
                Flag::None => none += 1,
                Flag::Reject => rejected += 1,
            }
            let show = match self.filter {
                GridFilter::All => true,
                GridFilter::Picks => flag == Flag::Pick,
                GridFilter::Unflagged => flag == Flag::None,
                GridFilter::Rejected => flag == Flag::Reject,
            };
            if show {
                shown.push(i);
            }
            if f.auto == AutoConvert::Queued || f.convert_ticket.is_some_and(|t| t.auto) {
                auto_busy_frame = true;
            }
            if f.auto == AutoConvert::Queued {
                auto_pending_frame = true;
            }
            frames.push(frame_summary_of(f));
        }
        let roll_running = self.auto.roll_pass == RollPass::Running;
        let auto_busy = roll_running || auto_busy_frame;
        let auto_pending = roll_running || auto_pending_frame;

        let mut rejects_skipped = 0;
        let mut export_n = 0;
        if self.selected.is_empty() {
            for &i in &shown {
                if self.frames[i].sc.flag == Flag::Reject {
                    rejects_skipped += 1;
                } else {
                    export_n += 1;
                }
            }
        } else {
            export_n = self.selected.len();
        }
        let export_label = if self.selected.is_empty() {
            match self.filter {
                GridFilter::All if rejects_skipped == 0 => "Export all".to_string(),
                GridFilter::Picks => "Export picks".to_string(),
                _ if export_n == 0 => "Export".to_string(),
                _ => format!("Export {export_n}"),
            }
        } else if export_n == 0 {
            "Export".to_string()
        } else {
            format!("Export {export_n}")
        };
        RollSnapshot {
            revision: self.revision(),
            screen: self.screen(),
            view: self.view,
            folder: self.folder.clone(),
            roll_name: self.roll_display_name(),
            single_mode: self.single_mode,
            frames,
            shown,
            selected: self.sel_vec(),
            anchor: self.anchor,
            active: self.active,
            filter: self.filter,
            filter_counts: (picks, none, rejected),
            export_label,
            rejects_skipped,
            has_clipboard: self.clipboard.is_some(),
            busy: self.jobs.busy(),
            auto_busy,
            auto_pending,
            film_dialog_pending: self.auto.awaiting_film_dialog,
            auto_progress: self.auto.progress,
            roll_pass: self.auto.roll_pass,
            exposure_note: self.auto.exposure_note,
            export_progress: self.export_progress,
            toasts: self.toasts.clone(),
            convert_dialog: self.convert_dialog.clone(),
            export_targets: self.export_targets.clone(),
            exposure_prompt: self.exposure_prompt.as_ref().map(|(items, spread)| {
                ExposurePromptSummary {
                    count: items.len(),
                    spread: *spread,
                }
            }),
            roll_info: self.roll.info.clone(),
            roll_dialog: self.roll.dialog.clone(),
            roll_banner: self.roll.banner.clone(),
            projects: self.project_rows(),
            defaults: self.defaults_summary(),
            has_modal: self.has_modal(),
        }
    }

    /// The Projects list in its saved order, with each row's loaded details
    /// and cover image ids.
    pub fn project_rows(&self) -> Vec<ProjectRow> {
        self.defaults
            .projects
            .iter()
            .map(|dir| ProjectRow {
                dir: dir.clone(),
                summary: self.roll.summaries.get(dir).cloned(),
                cover_ids: self.covers.get(dir).cloned().unwrap_or_default(),
            })
            .collect()
    }

    /// Persisted defaults a UI seeds its dialogs and "reset" actions with.
    pub fn defaults_summary(&self) -> DefaultsSummary {
        DefaultsSummary {
            settings: self.defaults.settings.clone(),
            export: self.defaults.export.clone(),
            presets: self.defaults.export_presets.clone(),
            last_folder: self.defaults.last_folder.clone(),
        }
    }

    /// The open editor frame as an [`EditorSnapshot`], or `None` when no
    /// frame is open. Sections are compared against the frame's baseline
    /// (its settings with every adjustment section reset).
    pub fn editor_snapshot(&self, preview: &PreviewEngine) -> Option<EditorSnapshot> {
        let index = self.editor_index()?;
        let f_ref = self.frames.get(index)?;
        let frame = frame_summary_of(f_ref);
        let baseline = self.baseline_settings(index, &f_ref.sc.settings);
        let analysis_stale = f_ref
            .sc
            .analysis
            .as_ref()
            .is_some_and(|a| a.key != f_ref.sc.settings.analysis_key());
        let has_roll = f_ref.sc.roll.is_some();
        let (source_size, full_size, editor_loading, editor_error) = match &self.editor_image {
            ProxyState::Ready(src) => (
                Some([src.width, src.height]),
                Some([src.info.full_width, src.info.full_height]),
                false,
                None,
            ),
            ProxyState::Loading => (None, None, true, None),
            ProxyState::Failed(msg) => (None, None, false, Some(msg.clone())),
            ProxyState::NotLoaded => (None, None, false, None),
        };
        let mut defaults = self.reset_edits_owned(index, f_ref.sc.settings.clone());
        if defaults.wb_mode == f_ref.sc.settings.wb_mode {
            defaults.wb_temp = f_ref.sc.settings.wb_temp;
            defaults.wb_tint = f_ref.sc.settings.wb_tint;
        }
        let can_reset = defaults != f_ref.sc.settings;
        let can_undo = self.history.can_undo_for(&f_ref.path);
        let can_redo = self.history.can_redo_for(&f_ref.path);
        let sections = [
            EditSection::Basic,
            EditSection::Tone,
            EditSection::WhiteBalance,
            EditSection::Colour,
            EditSection::PrintCharacter,
        ]
        .into_iter()
        .map(|section| SectionState {
            section,
            title: section.title().to_string(),
            modified: section.modified(&f_ref.sc.settings, &baseline),
        })
        .collect();
        Some(EditorSnapshot {
            revision: self.revision(),
            index,
            frame,
            sections,
            hist: preview.hist,
            hist_frozen: preview.hist_frozen,
            curves: preview.curves.clone(),
            preview_size: preview.size,
            source_size,
            full_size,
            analysis_stale,
            has_roll,
            editor_loading,
            editor_error,
            can_reset,
            can_undo,
            can_redo,
            gpu_neg_id: preview.gpu_neg.as_ref().map(|d| d.id),
            gpu_view_id: preview.gpu_view.as_ref().map(|d| d.id),
            gpu_before_id: preview.gpu_before.as_ref().map(|d| d.id),
            gpu_local_id: preview
                .gpu_view
                .as_ref()
                .and_then(|v| v.local.as_ref())
                .map(|d| d.id),
            can_paste_prev: self.prev_edit.is_some(),
            defaults: self.defaults_summary(),
        })
    }
}

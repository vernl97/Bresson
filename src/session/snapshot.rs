//! Lightweight serializable read models of the session: enough for a UI
//! (local or remote) to render the Projects list, the roll grid and the
//! editor without touching pixel buffers. Images travel by id through the
//! session's image registry; the GPU buffer ids here say which buffers a
//! frame of the preview currently needs.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Session;
use super::preview::PreviewEngine;
use super::types::{
    AutoConvert, ConvertDialog, EditSection, GridFilter, Progress, ProxyState, RollDialog,
    RollPass, RollSummary, Screen, Toast, View,
};
use crate::engine::settings::{ExportPreset, ExportSettings, FilmMetadata, Settings};
use crate::engine::sidecar::{Flag, RollInfo};

/// A frame proxy's load state, without the proxy pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProxyKind {
    NotLoaded,
    Loading,
    Ready,
    Failed { message: String },
}

/// One frame as the grid and editor headers render it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameSummary {
    pub path: PathBuf,
    pub name: String,
    pub flag: Flag,
    pub settings: Settings,
    pub metadata: FilmMetadata,
    pub converted: bool,
    pub is_roll: bool,
    pub proxy: ProxyKind,
    pub exporting: bool,
    pub auto: AutoConvert,
    pub convert_pending: bool,
    pub dirty: bool,
    pub thumb_id: Option<u64>,
    pub thumb_neg_id: Option<u64>,
}

/// A paused roll conversion: how many frames wait, and their EV spread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExposurePromptSummary {
    pub count: usize,
    pub spread: f64,
}

/// One row of the Projects list: the folder, its loaded details and the
/// ids of its cover images (see [`Session::covers`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectRow {
    pub dir: PathBuf,
    /// The roll's details, once the pool has loaded them.
    pub summary: Option<RollSummary>,
    pub cover_ids: Vec<u64>,
}

/// Persisted defaults a UI needs to seed its dialogs and "reset" actions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DefaultsSummary {
    /// The settings a frame starts from, and "reset all" returns to.
    pub settings: Settings,
    /// The last export options, and the user's own export presets.
    pub export: ExportSettings,
    pub presets: Vec<ExportPreset>,
    /// The folder the native open panel should start in.
    pub last_folder: Option<PathBuf>,
}

/// Everything the Projects list, the roll grid, the top bar and the dialogs
/// render from, in one clone. `revision` changes whenever the session does,
/// so a UI can skip re-rendering an unchanged snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RollSnapshot {
    pub revision: u64,
    pub screen: Screen,
    pub view: View,
    pub folder: Option<PathBuf>,
    pub roll_name: Option<String>,
    pub single_mode: bool,
    pub frames: Vec<FrameSummary>,
    pub shown: Vec<usize>,
    pub selected: Vec<usize>,
    pub anchor: Option<usize>,
    pub active: Option<usize>,
    pub filter: GridFilter,
    pub filter_counts: (usize, usize, usize),
    pub export_label: String,
    pub rejects_skipped: usize,
    pub has_clipboard: bool,
    pub busy: usize,
    pub auto_busy: bool,
    pub auto_pending: bool,
    pub auto_progress: Progress,
    pub roll_pass: RollPass,
    pub exposure_note: Option<f64>,
    pub export_progress: Progress,
    pub toasts: Vec<Toast>,
    pub convert_dialog: Option<ConvertDialog>,
    pub export_targets: Option<Vec<usize>>,
    pub exposure_prompt: Option<ExposurePromptSummary>,
    pub roll_info: Option<RollInfo>,
    pub roll_dialog: Option<RollDialog>,
    pub roll_banner: Option<RollDialog>,
    pub projects: Vec<ProjectRow>,
    pub defaults: DefaultsSummary,
    pub has_modal: bool,
}

/// One editor sidebar section and whether it differs from its default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionState {
    pub section: EditSection,
    pub title: String,
    pub modified: bool,
}

/// Everything the editor renders from, in one clone. The GPU ids are
/// those of the preview engine's installed buffers (`None` in CPU mode).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorSnapshot {
    pub revision: u64,
    pub index: usize,
    pub frame: FrameSummary,
    pub sections: Vec<SectionState>,
    #[serde(with = "hist_serde")]
    pub hist: [[u32; 256]; 3],
    pub hist_frozen: bool,
    pub curves: Vec<[f32; 4]>,
    pub preview_size: Option<[usize; 2]>,
    #[serde(default)]
    pub source_size: Option<[usize; 2]>,
    #[serde(default)]
    pub full_size: Option<[usize; 2]>,
    #[serde(default)]
    pub analysis_stale: bool,
    #[serde(default)]
    pub has_roll: bool,
    #[serde(default)]
    pub editor_loading: bool,
    #[serde(default)]
    pub editor_error: Option<String>,
    #[serde(default)]
    pub can_reset: bool,
    #[serde(default)]
    pub can_undo: bool,
    #[serde(default)]
    pub can_redo: bool,
    pub gpu_neg_id: Option<u64>,
    pub gpu_view_id: Option<u64>,
    pub gpu_before_id: Option<u64>,
    pub gpu_local_id: Option<u64>,
    pub can_paste_prev: bool,
    pub defaults: DefaultsSummary,
}

/// `[[u32; 256]; 3]` as nested sequences: serde's array impls stop at 32
/// elements, so the histogram rides as three `Vec<u32>` rows (identical
/// wire shape).
mod hist_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(hist: &[[u32; 256]; 3], ser: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let rows: Vec<&[u32]> = hist.iter().map(|row| &row[..]).collect();
        rows.serialize(ser)
    }

    pub fn deserialize<'de, D>(de: D) -> Result<[[u32; 256]; 3], D::Error>
    where
        D: Deserializer<'de>,
    {
        let rows = Vec::<Vec<u32>>::deserialize(de)?;
        let mut hist = [[0u32; 256]; 3];
        for (row, src) in hist.iter_mut().zip(rows.iter()) {
            let n = row.len().min(src.len());
            row[..n].copy_from_slice(&src[..n]);
        }
        Ok(hist)
    }
}

impl Session {
    /// Frame `i` as a [`FrameSummary`], or `None` past the last frame.
    pub fn frame_summary(&self, i: usize) -> Option<FrameSummary> {
        let f = self.frames.get(i)?;
        Some(FrameSummary {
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
        })
    }

    /// The whole roll screen as a [`RollSnapshot`].
    pub fn roll_snapshot(&self) -> RollSnapshot {
        let shown = self.shown_frames();
        let rejects_skipped = if self.selected.is_empty() {
            shown
                .iter()
                .filter(|&&i| self.frames[i].sc.flag == Flag::Reject)
                .count()
        } else {
            0
        };
        let export_n = if self.selected.is_empty() {
            shown
                .iter()
                .filter(|&&i| self.frames[i].sc.flag != Flag::Reject)
                .count()
        } else {
            self.selected.len()
        };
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
            frames: (0..self.frames.len())
                .filter_map(|i| self.frame_summary(i))
                .collect(),
            shown,
            selected: self.sel_vec(),
            anchor: self.anchor,
            active: self.active,
            filter: self.filter,
            filter_counts: self.filter_counts(),
            export_label,
            rejects_skipped,
            has_clipboard: self.clipboard.is_some(),
            busy: self.jobs.busy(),
            auto_busy: self.auto_busy(),
            auto_pending: self.auto_pending(),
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
        let frame = self.frame_summary(index)?;
        let baseline = self.baseline_settings(index, &self.frames[index].sc.settings);
        let f_ref = &self.frames[index];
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
        let mut defaults = f_ref.sc.settings.clone();
        self.reset_edits(index, &mut defaults);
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
            modified: section.modified(&frame.settings, &baseline),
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

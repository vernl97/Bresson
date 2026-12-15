//! Lightweight serializable read models of the session: enough for a UI
//! (local or remote) to render the Projects list, the roll grid and the
//! editor without touching pixel buffers. Images travel by id through the
//! session's image registry; the GPU buffer ids here say which buffers a
//! frame of the preview currently needs.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::types::{
    AutoConvert, ConvertDialog, EditSection, GridFilter, Progress, RollDialog, RollPass,
    RollSummary, Screen, Toast, View,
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
    pub film_dialog_pending: bool,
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

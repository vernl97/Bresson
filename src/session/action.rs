//! User actions forwarded from the UI layer into [`Session`].
//!
//! UI widgets translate clicks, drags, menus, and keyboard shortcuts into
//! [`Action`] values and dispatch them through [`Session::dispatch`].

use std::path::PathBuf;

use crate::engine::settings::{ExportPreset, ExportSettings, FilmMetadata, Settings, Source};
use crate::engine::sidecar::{Flag, RollInfo};

use serde::{Deserialize, Serialize};

use super::Session;
use super::types::{ConvertDialog, EditSection, GridFilter};

/// High-level user intent handled by [`Session`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    // ---- Library & navigation ---------------------------------------------
    OpenFolder {
        dir: PathBuf,
    },
    OpenFiles {
        files: Vec<PathBuf>,
    },
    OpenDropped {
        paths: Vec<PathBuf>,
    },
    CloseToProjects,
    ShowProjects,

    // ---- Selection & culling ----------------------------------------------
    SetFilter {
        filter: GridFilter,
    },
    SelectAllShown,
    ClearSelection,
    SetSelection {
        indices: Vec<usize>,
        active: Option<usize>,
        anchor: Option<usize>,
    },
    SetFlag {
        indices: Vec<usize>,
        flag: Flag,
    },
    FlagSelection {
        flag: Flag,
    },

    // ---- Batch edits & history --------------------------------------------
    CopySettings,
    PasteSettings,
    PasteSettingsTo {
        indices: Vec<usize>,
    },
    PasteEditTo {
        indices: Vec<usize>,
        settings: Settings,
    },
    RotateFrames {
        indices: Vec<usize>,
        clockwise: bool,
    },
    DetectFrames {
        indices: Vec<usize>,
    },
    Undo,
    Redo,
    UndoFrame {
        path: PathBuf,
    },
    RedoFrame {
        path: PathBuf,
    },

    // ---- Conversion & auto ------------------------------------------------
    OpenConvertDialog {
        targets: Vec<usize>,
        as_roll: bool,
    },
    OpenConvertFor {
        targets: Vec<usize>,
    },
    ConfirmConvertDialog {
        dialog: ConvertDialog,
    },
    ContinueExposureVariance,
    DismissExposurePrompt,
    Convert {
        indices: Vec<usize>,
        as_roll: bool,
    },
    Unconvert {
        indices: Vec<usize>,
    },
    StopAuto,
    DismissExposureNote,
    DismissFilmDialog,
    SetRollSource {
        source: Source,
    },
    MakeContactSheet {
        indices: Vec<usize>,
    },

    // ---- Export -----------------------------------------------------------
    OpenExportDialog {
        targets: Vec<usize>,
    },
    ConfirmExport {
        targets: Vec<usize>,
        settings: ExportSettings,
    },
    /// Export frames to a temporary folder for a macOS share service.
    ShareExport {
        targets: Vec<usize>,
        settings: ExportSettings,
    },
    SetExportDir {
        dir: Option<PathBuf>,
    },

    // ---- Roll & projects --------------------------------------------------
    OpenRollDialog {
        dir: PathBuf,
        new: bool,
    },
    ConfirmRollDialog {
        dir: PathBuf,
        info: RollInfo,
        source: Option<Source>,
    },
    DismissNewRollDialog {
        dir: PathBuf,
    },
    SaveRollInfo {
        dir: PathBuf,
        info: RollInfo,
    },
    RemoveProject {
        dir: PathBuf,
    },
    RelocateProject {
        old: PathBuf,
        new: PathBuf,
    },
    RequestRollCover {
        dir: PathBuf,
    },

    // ---- Editor -----------------------------------------------------------
    OpenEditor {
        index: usize,
        retry_if_failed: bool,
    },
    LeaveEditor,
    GotoFrame {
        current: usize,
        delta: isize,
    },
    FlipFrameHorizontal {
        index: usize,
    },
    RotateFrame {
        index: usize,
        clockwise: bool,
    },
    FlagFrame {
        index: usize,
        flag: Flag,
    },
    FrameMetadataChanged {
        index: usize,
    },
    ApplyMetadataToRoll {
        index: usize,
    },
    BeginEdit {
        index: usize,
    },
    PreviewEdit {
        index: usize,
        settings: Settings,
    },
    CommitEdit {
        index: usize,
        settings: Settings,
    },
    CancelEdit,
    SaveAsDefault {
        index: usize,
    },
    ApplyDefault {
        index: usize,
    },
    ResetEdits {
        index: usize,
    },
    ResetSection {
        index: usize,
        section: EditSection,
    },
    UpdateFrameMetadata {
        index: usize,
        metadata: FilmMetadata,
    },
    DismissConvertDialog,
    DismissExportDialog,
    UpdateExportDefaults {
        settings: ExportSettings,
        presets: Vec<ExportPreset>,
    },
    SaveAll,
}

impl Session {
    /// Execute a user action against session state.
    pub fn dispatch(&mut self, action: Action) {
        self.prune_toasts();
        match action {
            Action::OpenFolder { dir } => self.open_folder(&dir),
            Action::OpenFiles { files } => self.open_files(files),
            Action::OpenDropped { paths } => self.open_dropped(paths),
            Action::CloseToProjects => self.close_to_projects(),
            Action::ShowProjects => self.show_projects(),

            Action::SetFilter { filter } => self.filter = filter,
            Action::SelectAllShown => self.select_all_shown(),
            Action::ClearSelection => self.clear_selection(),
            Action::SetSelection {
                indices,
                active,
                anchor,
            } => self.set_selection(&indices, active, anchor),
            Action::SetFlag { indices, flag } => self.set_flag(&indices, flag),
            Action::FlagSelection { flag } => self.flag_selection(flag),

            Action::CopySettings => self.copy_settings(),
            Action::PasteSettings => self.paste_settings(),
            Action::PasteSettingsTo { indices } => self.paste_settings_to(indices),
            Action::PasteEditTo { indices, settings } => self.paste_edit_to(indices, &settings),
            Action::RotateFrames { indices, clockwise } => self.rotate_frames(&indices, clockwise),
            Action::DetectFrames { indices } => self.detect_frames(&indices),
            Action::Undo => {
                self.history_step(true);
            }
            Action::Redo => {
                self.history_step(false);
            }
            Action::UndoFrame { path } => {
                self.history_step_for(&path, true);
            }
            Action::RedoFrame { path } => {
                self.history_step_for(&path, false);
            }

            Action::OpenConvertDialog { targets, as_roll } => {
                self.open_convert_dialog(targets, as_roll)
            }
            Action::OpenConvertFor { targets } => self.open_convert_for(targets),
            Action::ConfirmConvertDialog { dialog } => self.confirm_convert_dialog(dialog),
            Action::ContinueExposureVariance => self.continue_exposure_variance(),
            Action::DismissExposurePrompt => self.dismiss_exposure_prompt(),
            Action::Convert { indices, as_roll } => self.convert(indices, as_roll),
            Action::Unconvert { indices } => self.unconvert(&indices),
            Action::StopAuto => self.stop_auto(),
            Action::DismissExposureNote => self.auto.exposure_note = None,
            Action::DismissFilmDialog => self.dismiss_film_dialog(),
            Action::SetRollSource { source } => self.set_roll_source(source),
            Action::MakeContactSheet { indices } => self.make_contact_sheet(indices),

            Action::OpenExportDialog { targets } => self.open_export_dialog(targets),
            Action::ConfirmExport { targets, settings } => self.confirm_export(targets, settings),
            Action::ShareExport { targets, settings } => self.share_export(targets, settings),
            Action::SetExportDir { dir } => self.set_export_dir(dir),

            Action::OpenRollDialog { dir, new } => self.open_roll_dialog(&dir, new),
            Action::ConfirmRollDialog { dir, info, source } => {
                self.confirm_roll_dialog(dir, info, source)
            }
            Action::DismissNewRollDialog { dir } => self.dismiss_new_roll_dialog(&dir),
            Action::SaveRollInfo { dir, info } => self.save_roll_info(&dir, info),
            Action::RemoveProject { dir } => self.remove_project(&dir),
            Action::RelocateProject { old, new } => self.relocate_project(&old, &new),
            Action::RequestRollCover { dir } => self.request_cover(&dir),

            Action::OpenEditor {
                index,
                retry_if_failed,
            } => self.open_editor(index, retry_if_failed),
            Action::LeaveEditor => self.leave_editor(),
            Action::GotoFrame { current, delta } => self.goto_frame(current, delta),
            Action::FlipFrameHorizontal { index } => self.flip_frame_horizontal(index),
            Action::RotateFrame { index, clockwise } => self.rotate_frame(index, clockwise),
            Action::FlagFrame { index, flag } => self.flag_frame_with_toast(index, flag),
            Action::FrameMetadataChanged { index } => self.on_frame_metadata_changed(index),
            Action::ApplyMetadataToRoll { index } => self.apply_metadata_to_roll(index),
            Action::BeginEdit { index } => self.begin_edit(index),
            Action::PreviewEdit { index, settings } => {
                self.preview_edit(index, settings);
            }
            Action::CommitEdit { index, settings } => {
                self.commit_edit(index, settings);
            }
            Action::CancelEdit => self.cancel_edit(),
            Action::SaveAsDefault { index } => self.save_as_default(index),
            Action::ApplyDefault { index } => self.apply_default(index),
            Action::ResetEdits { index } => self.reset_frame_edits(index),
            Action::ResetSection { index, section } => self.reset_frame_section(index, section),
            Action::UpdateFrameMetadata { index, metadata } => {
                self.update_frame_metadata(index, metadata)
            }
            Action::DismissConvertDialog => self.convert_dialog = None,
            Action::DismissExportDialog => self.export_targets = None,
            Action::UpdateExportDefaults { settings, presets } => {
                self.defaults.export = settings;
                self.defaults.export_presets = presets;
                self.save_defaults();
            }
            Action::SaveAll => self.save_all(),
        }
        self.bump_revision();
        self.debug_assert_invariants();
    }
}

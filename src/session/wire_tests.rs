//! Headless wire-format tests: exhaustive JSON round-trips for actions and
//! events, snapshot/registry checks, and a pure-JSON session replay.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::preview::PreviewEngine;
use super::{
    Action, ConvertDialog, EditSection, EditorSnapshot, GridFilter, ImageRegistry, ProxyKind,
    RenderedImage, RgbaImage, RollSnapshot, Session, SessionEvent,
};
use crate::engine::settings::{ExportFormat, ExportSettings, FilmMetadata, Settings, Source};
use crate::engine::sidecar::{Flag, RollInfo};

fn dispatch_json(session: &mut Session, json: &str) {
    let action: Action = serde_json::from_str(json).unwrap();
    session.dispatch(action);
}

/// No wildcard arm: a new variant fails to compile until its kind is added.
fn action_kind(action: &Action) -> &'static str {
    match action {
        Action::OpenFolder { .. } => "open_folder",
        Action::OpenFiles { .. } => "open_files",
        Action::OpenDropped { .. } => "open_dropped",
        Action::CloseToProjects => "close_to_projects",
        Action::ShowProjects => "show_projects",
        Action::SetFilter { .. } => "set_filter",
        Action::SelectAllShown => "select_all_shown",
        Action::ClearSelection => "clear_selection",
        Action::SetSelection { .. } => "set_selection",
        Action::SetFlag { .. } => "set_flag",
        Action::FlagSelection { .. } => "flag_selection",
        Action::CopySettings => "copy_settings",
        Action::PasteSettings => "paste_settings",
        Action::PasteSettingsTo { .. } => "paste_settings_to",
        Action::PasteEditTo { .. } => "paste_edit_to",
        Action::RotateFrames { .. } => "rotate_frames",
        Action::DetectFrames { .. } => "detect_frames",
        Action::Undo => "undo",
        Action::Redo => "redo",
        Action::UndoFrame { .. } => "undo_frame",
        Action::RedoFrame { .. } => "redo_frame",
        Action::OpenConvertDialog { .. } => "open_convert_dialog",
        Action::OpenConvertFor { .. } => "open_convert_for",
        Action::ConfirmConvertDialog { .. } => "confirm_convert_dialog",
        Action::ContinueExposureVariance => "continue_exposure_variance",
        Action::DismissExposurePrompt => "dismiss_exposure_prompt",
        Action::Convert { .. } => "convert",
        Action::Unconvert { .. } => "unconvert",
        Action::StopAuto => "stop_auto",
        Action::DismissExposureNote => "dismiss_exposure_note",
        Action::SetRollSource { .. } => "set_roll_source",
        Action::MakeContactSheet { .. } => "make_contact_sheet",
        Action::OpenExportDialog { .. } => "open_export_dialog",
        Action::ConfirmExport { .. } => "confirm_export",
        Action::ShareExport { .. } => "share_export",
        Action::SetExportDir { .. } => "set_export_dir",
        Action::OpenRollDialog { .. } => "open_roll_dialog",
        Action::ConfirmRollDialog { .. } => "confirm_roll_dialog",
        Action::DismissNewRollDialog { .. } => "dismiss_new_roll_dialog",
        Action::SaveRollInfo { .. } => "save_roll_info",
        Action::RemoveProject { .. } => "remove_project",
        Action::RelocateProject { .. } => "relocate_project",
        Action::RequestRollCover { .. } => "request_roll_cover",
        Action::OpenEditor { .. } => "open_editor",
        Action::LeaveEditor => "leave_editor",
        Action::GotoFrame { .. } => "goto_frame",
        Action::FlipFrameHorizontal { .. } => "flip_frame_horizontal",
        Action::RotateFrame { .. } => "rotate_frame",
        Action::FlagFrame { .. } => "flag_frame",
        Action::FrameMetadataChanged { .. } => "frame_metadata_changed",
        Action::ApplyMetadataToRoll { .. } => "apply_metadata_to_roll",
        Action::BeginEdit { .. } => "begin_edit",
        Action::PreviewEdit { .. } => "preview_edit",
        Action::CommitEdit { .. } => "commit_edit",
        Action::CancelEdit => "cancel_edit",
        Action::SaveAsDefault { .. } => "save_as_default",
        Action::ApplyDefault { .. } => "apply_default",
        Action::ResetEdits { .. } => "reset_edits",
        Action::ResetSection { .. } => "reset_section",
        Action::UpdateFrameMetadata { .. } => "update_frame_metadata",
        Action::DismissConvertDialog => "dismiss_convert_dialog",
        Action::DismissExportDialog => "dismiss_export_dialog",
        Action::UpdateExportDefaults { .. } => "update_export_defaults",
        Action::SaveAll => "save_all",
    }
}

fn event_kind(event: &SessionEvent) -> &'static str {
    match event {
        SessionEvent::ThumbRendered { .. } => "thumb_rendered",
        SessionEvent::ClearNegativeThumb { .. } => "clear_negative_thumb",
        SessionEvent::RollCoverRendered { .. } => "roll_cover_rendered",
        SessionEvent::ClearRollCover { .. } => "clear_roll_cover",
        SessionEvent::ClearAllRollCovers => "clear_all_roll_covers",
        SessionEvent::EditorOpened { .. } => "editor_opened",
        SessionEvent::EditorImageLoaded { .. } => "editor_image_loaded",
        SessionEvent::EditorCommitted { .. } => "editor_committed",
        SessionEvent::EditorClosed { .. } => "editor_closed",
        SessionEvent::InvalidateEditor => "invalidate_editor",
        SessionEvent::ScrollGridTo { .. } => "scroll_grid_to",
        SessionEvent::ResetGridForRoll => "reset_grid_for_roll",
        SessionEvent::ClearAllFrameTextures => "clear_all_frame_textures",
        SessionEvent::ShareExported { .. } => "share_exported",
    }
}

// One representative per variant, kept one-per-line so the table stays scannable.
#[rustfmt::skip]
fn all_actions() -> Vec<Action> {
    let dir = PathBuf::from("/tmp/wire/roll");
    let file = PathBuf::from("/tmp/wire/roll/a.tif");
    let dialog = ConvertDialog { targets: vec![0], as_roll: false, settings: Settings::default() };
    vec![
        Action::OpenFolder { dir: dir.clone() },
        Action::OpenFiles { files: vec![file.clone()] },
        Action::OpenDropped { paths: vec![dir.clone(), file.clone()] },
        Action::CloseToProjects,
        Action::ShowProjects,
        Action::SetFilter { filter: GridFilter::Picks },
        Action::SelectAllShown,
        Action::ClearSelection,
        Action::SetSelection { indices: vec![0, 2], active: Some(2), anchor: Some(0) },
        Action::SetFlag { indices: vec![0, 2], flag: Flag::Pick },
        Action::FlagSelection { flag: Flag::Reject },
        Action::CopySettings,
        Action::PasteSettings,
        Action::PasteSettingsTo { indices: vec![1] },
        Action::PasteEditTo { indices: vec![1], settings: Settings::default() },
        Action::RotateFrames { indices: vec![0], clockwise: true },
        Action::DetectFrames { indices: vec![0, 1] },
        Action::Undo,
        Action::Redo,
        Action::UndoFrame { path: file.clone() },
        Action::RedoFrame { path: file.clone() },
        Action::OpenConvertDialog { targets: vec![0], as_roll: true },
        Action::OpenConvertFor { targets: vec![0, 1] },
        Action::ConfirmConvertDialog { dialog },
        Action::ContinueExposureVariance,
        Action::DismissExposurePrompt,
        Action::Convert { indices: vec![0], as_roll: false },
        Action::Unconvert { indices: vec![0] },
        Action::StopAuto,
        Action::DismissExposureNote,
        Action::SetRollSource { source: Source::TifScan },
        Action::MakeContactSheet { indices: vec![0] },
        Action::OpenExportDialog { targets: vec![0] },
        Action::ConfirmExport { targets: vec![0], settings: ExportSettings::default() },
        Action::ShareExport { targets: vec![0], settings: ExportSettings::default() },
        Action::SetExportDir { dir: Some(dir.clone()) },
        Action::OpenRollDialog { dir: dir.clone(), new: true },
        Action::ConfirmRollDialog { dir: dir.clone(), info: RollInfo::default(), source: Some(Source::VueScanRaw) },
        Action::DismissNewRollDialog { dir: dir.clone() },
        Action::SaveRollInfo { dir: dir.clone(), info: RollInfo::default() },
        Action::RemoveProject { dir: dir.clone() },
        Action::RelocateProject { old: dir.clone(), new: PathBuf::from("/tmp/wire/roll2") },
        Action::RequestRollCover { dir: dir.clone() },
        Action::OpenEditor { index: 2, retry_if_failed: true },
        Action::LeaveEditor,
        Action::GotoFrame { current: 1, delta: -1 },
        Action::FlipFrameHorizontal { index: 0 },
        Action::RotateFrame { index: 0, clockwise: false },
        Action::FlagFrame { index: 0, flag: Flag::None },
        Action::FrameMetadataChanged { index: 0 },
        Action::ApplyMetadataToRoll { index: 0 },
        Action::BeginEdit { index: 0 },
        Action::PreviewEdit { index: 0, settings: Settings::default() },
        Action::CommitEdit { index: 0, settings: Settings::default() },
        Action::CancelEdit,
        Action::SaveAsDefault { index: 0 },
        Action::ApplyDefault { index: 0 },
        Action::ResetEdits { index: 0 },
        Action::ResetSection { index: 0, section: EditSection::Basic },
        Action::UpdateFrameMetadata { index: 0, metadata: FilmMetadata::default() },
        Action::DismissConvertDialog,
        Action::DismissExportDialog,
        Action::UpdateExportDefaults { settings: ExportSettings::default(), presets: vec![] },
        Action::SaveAll,
    ]
}

#[rustfmt::skip]
fn all_events() -> Vec<SessionEvent> {
    let dir = PathBuf::from("/tmp/wire/roll");
    let file = PathBuf::from("/tmp/wire/roll/a.tif");
    vec![
        SessionEvent::ThumbRendered { path: file.clone(), negative: false, image_id: 7, width: 2, height: 3 },
        SessionEvent::ClearNegativeThumb { path: file.clone() },
        SessionEvent::RollCoverRendered { dir: dir.clone(), image_ids: vec![1, 2] },
        SessionEvent::ClearRollCover { dir: dir.clone() },
        SessionEvent::ClearAllRollCovers,
        SessionEvent::EditorOpened { path: file.clone(), retry_load: true },
        SessionEvent::EditorImageLoaded { path: file.clone(), ok: false, error: Some("boom".into()) },
        SessionEvent::EditorCommitted { path: file.clone() },
        SessionEvent::EditorClosed { reset: true },
        SessionEvent::InvalidateEditor,
        SessionEvent::ScrollGridTo { index: 3 },
        SessionEvent::ResetGridForRoll,
        SessionEvent::ClearAllFrameTextures,
        SessionEvent::ShareExported { paths: vec![file.clone()], error: None },
    ]
}

#[test]
fn action_wire_round_trip_exhaustive() {
    let actions = all_actions();
    assert_eq!(actions.len(), 64);
    for action in &actions {
        let json = serde_json::to_string(action).unwrap();
        let back: Action = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, action, "{json}");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let kind = value
            .get("kind")
            .and_then(|k| k.as_str())
            .expect("kind tag is a string");
        assert_eq!(kind, action_kind(action), "{json}");
    }
    let bogus = r#"{"kind":"open_folder","dir":"/tmp","bogus":1}"#;
    assert!(serde_json::from_str::<Action>(bogus).is_err());
}

#[test]
fn event_wire_round_trip_exhaustive() {
    let events = all_events();
    assert_eq!(events.len(), 14);
    for event in &events {
        let json = serde_json::to_string(event).unwrap();
        let back: SessionEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, event, "{json}");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let kind = value
            .get("kind")
            .and_then(|k| k.as_str())
            .expect("kind tag is a string");
        assert_eq!(kind, event_kind(event), "{json}");
    }
    let bogus = r#"{"kind":"scroll_grid_to","index":0,"bogus":1}"#;
    assert!(serde_json::from_str::<SessionEvent>(bogus).is_err());
}

#[test]
fn snapshot_and_image_registry_round_trip() {
    let mut session = Session::headless();
    let before = session.revision();
    session.dispatch(Action::ShowProjects);
    assert!(session.revision() > before);

    let roll = session.roll_snapshot();
    let roll_back: RollSnapshot =
        serde_json::from_str(&serde_json::to_string(&roll).unwrap()).unwrap();
    assert_eq!(roll_back, roll);

    let frame = session.new_frame(PathBuf::from("/tmp/wire/roll/a.tif"));
    session.frames.push(frame);
    session.open_editor(0, false);
    let editor = session
        .editor_snapshot(&PreviewEngine::default())
        .expect("editor is open");
    let editor_back: EditorSnapshot =
        serde_json::from_str(&serde_json::to_string(&editor).unwrap()).unwrap();
    assert_eq!(editor_back, editor);

    let mut registry = ImageRegistry::default();
    let rgb_id = registry.insert_rgb(RenderedImage::from_linear_rgb(&[[0.5, 0.25, 0.0]], 1, 1));
    let rgb = registry.get_rgb(rgb_id).expect("rgb stored");
    assert_eq!((rgb.width, rgb.height, rgb.rgb.len()), (1, 1, 3));
    assert!(registry.get_rgba(rgb_id).is_none());
    let rgba_id = registry.insert_rgba(RgbaImage::new(1, 1, vec![255, 0, 0, 255]));
    let rgba = registry.get_rgba(rgba_id).expect("rgba stored");
    assert_eq!(rgba.rgba, vec![255, 0, 0, 255]);
    assert!(registry.get_rgb(rgba_id).is_none());
    assert_eq!(registry.len(), 2);
    assert!(registry.release(rgb_id));
    assert!(registry.get_rgb(rgb_id).is_none());
    assert!(!registry.release(rgb_id));
    assert!(registry.release(rgba_id));
    assert!(registry.is_empty());
}

#[test]
fn json_replay_open_convert_export() {
    let base = std::env::temp_dir().join(format!("nlp-wire-replay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let roll_dir = base.join("roll");
    let config_dir = base.join("config");
    let export_dir = base.join("export");
    std::fs::create_dir_all(&roll_dir).unwrap();
    std::fs::create_dir_all(&config_dir).unwrap();
    let scan_path = roll_dir.join("synth.tif");
    crate::engine::testchart::write_synth_negative(&scan_path, 0.0).unwrap();

    let mut session = Session::open_with(Arc::new(|| {}), config_dir.clone(), None);
    let open_json = serde_json::json!({"kind": "open_folder", "dir": roll_dir}).to_string();
    dispatch_json(&mut session, &open_json);

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut thumb_id = None;
    while session.roll_snapshot().frames.first().map(|f| &f.proxy) != Some(&ProxyKind::Ready)
        || thumb_id.is_none()
    {
        assert!(Instant::now() < deadline, "proxy/thumbnail timed out");
        session.tick(&[0], false);
        for event in session.take_events() {
            if let SessionEvent::ThumbRendered {
                negative: false,
                image_id,
                ..
            } = event
            {
                thumb_id.get_or_insert(image_id);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        session.roll_snapshot().frames[0].proxy,
        ProxyKind::Ready,
        "proxy ready"
    );
    let image_id = thumb_id.expect("thumb_rendered carried an image_id");
    let pixels = session.images.get_rgb(image_id).expect("thumb pixels");
    assert!(pixels.width > 0 && pixels.height > 0 && !pixels.rgb.is_empty());
    let thumb = session.roll_snapshot().frames[0].thumb_id;
    assert_eq!(thumb, Some(image_id), "snapshot thumb id");
    // `release_image` is for ids a UI fetched outside a snapshot slot.
    let scratch =
        session
            .images
            .insert_rgb(RenderedImage::from_linear_rgb(&[[0.0, 0.0, 0.0]], 1, 1));
    assert!(session.release_image(scratch));
    assert!(session.images.get_rgb(scratch).is_none());

    let rev_before = session.revision();
    dispatch_json(
        &mut session,
        r#"{"kind":"convert","indices":[0],"as_roll":false}"#,
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    while !session
        .roll_snapshot()
        .frames
        .first()
        .is_some_and(|f| f.converted)
    {
        assert!(Instant::now() < deadline, "convert timed out");
        session.tick(&[0], false);
        let _ = session.take_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    let snap = session.roll_snapshot();
    let snap_back: RollSnapshot =
        serde_json::from_str(&serde_json::to_string(&snap).unwrap()).unwrap();
    assert_eq!(snap_back, snap);
    assert!(session.revision() > rev_before, "revision increased");

    let ex = ExportSettings {
        format: ExportFormat::Jpeg,
        output_dir: Some(export_dir.clone()),
        ..Default::default()
    };
    let export_json =
        serde_json::json!({"kind": "confirm_export", "targets": [0], "settings": ex}).to_string();
    dispatch_json(&mut session, &export_json);
    let deadline = Instant::now() + Duration::from_secs(15);
    while session.export_progress.running() || session.jobs.busy() != 0 {
        assert!(Instant::now() < deadline, "export timed out");
        session.tick(&[0], false);
        let _ = session.take_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(export_dir.join("synth-positive.jpg").is_file());
    assert!(config_dir.join("defaults.json").is_file());
    session.flush_on_close();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
#[rustfmt::skip]
fn set_selection_json_updates_session() {
    let mut session = Session::headless();
    for _ in 0..3 { session.frames.push(session.new_frame(PathBuf::from("/tmp/x.tif"))); }
    dispatch_json(&mut session, r#"{"kind":"set_selection","indices":[0,2],"active":2,"anchor":0}"#);
    assert_eq!(session.selected, [0, 2].into_iter().collect());
    assert_eq!((session.active, session.anchor), (Some(2), Some(0)));
    dispatch_json(&mut session, r#"{"kind":"set_selection","indices":[99],"active":99,"anchor":99}"#);
    assert!(session.selected.is_empty() && session.active.is_none() && session.anchor.is_none());
}

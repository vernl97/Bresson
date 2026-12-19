//! Headless Session tests: routing, filters, batch/editor history, roll info, conversion.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::jobs;
use super::types::{ConvertTicket, THUMB_SIZE};
use super::{
    Action, AutoConvert, ConvertDialog, Frame, GridFilter, ProxyState, RollDialog, RollPass,
    RollSummary, Screen, Session, SessionEvent, View, pick_cover, pick_leads, row_meta, time_ago,
};
use super::{JobResult, RenderedImage};
use crate::engine::curve::ChannelLevels;
use crate::engine::decode::SourceImage;
use crate::engine::frame::Detected;
use crate::engine::pipeline::{Analysis, AutoWb};
use crate::engine::settings::{ExportSettings, FilmMetadata, Settings, Source};
use crate::engine::sidecar::{Flag, RollInfo};
use crate::test_support::TempDir;

fn cleanup(dir: TempDir) {
    crate::engine::sidecar::flush();
    drop(dir);
}
fn frame(dir: &Path, name: &str) -> Frame {
    Session::headless().new_frame(dir.join(name))
}
fn session(dir: &Path, names: &[&str]) -> Session {
    let mut s = Session::headless();
    s.frames = names.iter().map(|n| frame(dir, n)).collect();
    s
}
fn has_invalidate(ev: &[SessionEvent]) -> bool {
    ev.iter()
        .any(|e| matches!(e, SessionEvent::InvalidateEditor))
}
fn has_committed(ev: &[SessionEvent], path: &Path) -> bool {
    ev.iter()
        .any(|e| matches!(e, SessionEvent::EditorCommitted { path: p } if p.as_path() == path))
}
fn synthetic_analysis() -> Analysis {
    Analysis {
        levels: [ChannelLevels {
            lo: 0.1,
            hi: 1.2,
            mid: 0.6,
            bow: 0.0,
        }; 3],
        auto_wb: AutoWb::default(),
        base: [0.85, 0.60, 0.40],
        key: Settings::default().analysis_key(),
        ev: None,
        axis: None,
        skin: None,
    }
}
fn src_image(width: usize) -> SourceImage {
    SourceImage {
        width,
        height: 1,
        data: vec![[0.0; 3]; width],
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    }
}
fn ticket(id: u64) -> ConvertTicket {
    ConvertTicket {
        id,
        crop: [0.0; 4],
        straighten: 0.0,
        auto: false,
    }
}
fn converted_frame(path: &Path, ticket_id: u64, width: usize) -> jobs::ConvertedFrame {
    jobs::ConvertedFrame {
        path: path.to_path_buf(),
        ticket: ticket_id,
        src: Arc::new(src_image(width)),
        thumb: src_image(2),
        analysis: synthetic_analysis(),
        detected: None,
    }
}

#[test]
fn screen_routing_and_modal_state() {
    let dir = TempDir::new("screen");
    let mut s = Session::headless();
    assert!(s.screen() == Screen::Welcome && !s.has_modal());
    s.defaults.projects.push(dir.join("roll-a"));
    s.show_projects();
    assert_eq!(s.screen(), Screen::Projects);
    s.folder = Some(dir.to_path_buf());
    s.roll.projects_open = false;
    assert_eq!(s.screen(), Screen::Roll); // open empty roll grid
    s.frames.push(frame(&dir, "a.tif"));
    s.roll.projects_open = true;
    assert_eq!(s.screen(), Screen::Roll); // frames win over Projects
    s.view = View::Editor;
    assert_eq!(s.screen(), Screen::Editor);
    s.view = View::Folder;
    s.export_targets = Some(vec![0]);
    assert!(s.has_modal());
    s.export_targets = None;
    s.convert_dialog = Some(ConvertDialog {
        targets: vec![0],
        as_roll: false,
        settings: Default::default(),
    });
    assert!(s.has_modal());
    s.convert_dialog = None;
    s.exposure_prompt = Some((Vec::new(), 1.5));
    assert!(s.has_modal());
    s.exposure_prompt = None;
    s.roll.dialog = Some(RollDialog {
        dir: dir.to_path_buf(),
        info: RollInfo::default(),
        new: false,
        source: None,
    });
    assert!(s.has_modal());
    s.roll.dialog = None;
    assert!(!s.has_modal());
}

#[test]
fn filter_counts_export_scope_and_flag_selection() {
    let dir = TempDir::new("filter");
    let mut s = session(&dir, &["a.tif", "b.tif", "c.tif", "d.tif"]);
    for (f, flag) in s
        .frames
        .iter_mut()
        .zip([Flag::Pick, Flag::None, Flag::Reject, Flag::None])
    {
        f.sc.flag = flag;
    }
    assert_eq!(s.filter_counts(), (1, 2, 1));
    assert_eq!(s.export_scope(), vec![0, 1, 3]); // All: rejected skipped
    assert_eq!(s.rejects_skipped(), 1);
    assert_eq!(s.export_label(), "Export 3");
    s.dispatch(Action::SetFilter {
        filter: GridFilter::Picks,
    });
    assert_eq!(s.filter, GridFilter::Picks);
    assert_eq!(s.export_scope(), vec![0]);
    assert_eq!(s.rejects_skipped(), 0);
    assert_eq!(s.export_label(), "Export picks");
    s.dispatch(Action::SetFilter {
        filter: GridFilter::Rejected,
    });
    assert_eq!(s.export_scope(), Vec::<usize>::new());
    assert_eq!(s.rejects_skipped(), 1);
    assert_eq!(s.export_label(), "Export");
    s.selected.insert(2); // selection wins, rejected included
    assert_eq!(s.export_scope(), vec![2]);
    assert_eq!(s.rejects_skipped(), 0);
    assert_eq!(s.export_label(), "Export 1");
    s.selected.clear();
    s.dispatch(Action::SetFilter {
        filter: GridFilter::All,
    });
    s.set_flag(&[2], Flag::None);
    assert_eq!(s.export_label(), "Export all"); // only when nothing skipped
    s.frames[1].sc.flag = Flag::Pick;
    s.dispatch(Action::SetFilter {
        filter: GridFilter::Picks,
    });
    s.selected.insert(0);
    s.active = Some(0);
    let _ = s.take_events();
    s.dispatch(Action::FlagSelection { flag: Flag::Reject }); // hides frame 0 under Picks
    assert_eq!(s.frames[0].sc.flag, Flag::Reject);
    assert_eq!(s.sel_vec(), vec![1]);
    assert_eq!(s.active, Some(1));
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::ScrollGridTo { index: 1 }))
    );
    s.dispatch(Action::FlagSelection { flag: Flag::None }); // last shown pick: nowhere to move
    assert!(s.selected.is_empty() && s.active.is_none());
    let ev = s.take_events();
    assert!(
        !ev.iter()
            .any(|e| matches!(e, SessionEvent::ScrollGridTo { index: _ }))
    );
}

#[test]
fn batch_copy_paste_rotate_and_undo_redo_dispatch() {
    let dir = TempDir::new("batch");
    let mut s = session(&dir, &["a.tif", "b.tif", "c.tif"]);
    s.frames[0].sc.settings.brightness = 12.0;
    s.frames[1].sc.settings.crop = [1.0, 2.0, 3.0, 4.0];
    s.selected.insert(0);
    s.active = Some(0);
    s.editor_path = Some(s.frames[1].path.clone()); // claim b is open in the editor
    s.editor_committed = Some(s.frames[1].sc.settings.clone());
    let path_b = s.frames[1].path.clone();
    s.dispatch(Action::CopySettings);
    assert_eq!(s.clipboard.as_ref().map(|c| c.brightness), Some(12.0));
    s.dispatch(Action::PasteSettingsTo {
        indices: vec![1, 2],
    });
    assert_eq!(
        (
            s.frames[1].sc.settings.brightness,
            s.frames[2].sc.settings.brightness
        ),
        (12.0, 12.0)
    );
    let ev = s.take_events();
    assert!(has_invalidate(&ev) && has_committed(&ev, &path_b));
    assert_eq!(s.editor_committed.as_ref().unwrap().brightness, 12.0);
    s.dispatch(Action::RotateFrames {
        indices: vec![1],
        clockwise: true,
    });
    assert_eq!(s.frames[1].sc.settings.rotation, 1);
    assert_eq!(s.frames[1].sc.settings.crop, [4.0, 1.0, 2.0, 3.0]);
    let ev = s.take_events();
    assert!(has_invalidate(&ev) && has_committed(&ev, &path_b));
    assert_eq!(s.editor_committed.as_ref().unwrap().brightness, 12.0);
    s.dispatch(Action::Undo);
    assert_eq!(s.frames[1].sc.settings.rotation, 0);
    assert_eq!(s.frames[1].sc.settings.crop, [1.0, 2.0, 3.0, 4.0]);
    let ev = s.take_events();
    assert!(has_committed(&ev, &path_b));
    assert_eq!(s.editor_committed.as_ref().unwrap().brightness, 12.0);
    s.dispatch(Action::Redo);
    assert_eq!(
        (
            s.frames[1].sc.settings.rotation,
            s.frames[1].sc.settings.brightness
        ),
        (1, 12.0)
    );
    s.dispatch(Action::Undo); // rotate
    s.dispatch(Action::Undo); // paste, one step for both frames
    assert_eq!(
        (
            s.frames[1].sc.settings.brightness,
            s.frames[2].sc.settings.brightness
        ),
        (0.0, 0.0)
    );
    s.dispatch(Action::Redo); // paste again
    assert_eq!(
        (
            s.frames[1].sc.settings.brightness,
            s.frames[2].sc.settings.brightness
        ),
        (12.0, 12.0)
    );
}

#[test]
fn editor_lifecycle_navigation_and_per_frame_history() {
    let dir = TempDir::new("editor");
    let mut s = session(&dir, &["a.tif", "b.tif", "c.tif"]);
    let paths: Vec<PathBuf> = s.frames.iter().map(|f| f.path.clone()).collect();
    let before0 = s.frames[0].sc.settings.clone();
    s.open_editor(0, false);
    assert_eq!(s.view, View::Editor);
    assert_eq!(s.screen(), Screen::Editor);
    assert_eq!(s.editor_path.as_deref(), Some(paths[0].as_path()));
    assert_eq!(s.editor_committed, Some(before0.clone()));
    assert_eq!(s.sel_vec(), vec![0]);
    let ev = s.take_events();
    assert!(ev.iter().any(
        |e| matches!(e, SessionEvent::EditorOpened { path, retry_load: false } if path == &paths[0])
    ));
    assert!(!s.apply_editor_change(0, &before0, before0.clone())); // unchanged: rejected
    let mut edit0 = before0.clone();
    edit0.brightness = 20.0;
    assert!(s.apply_editor_change(0, &before0, edit0.clone()));
    s.track_editor_history(0, true);
    assert_eq!(s.editor_committed, Some(before0.clone())); // still dragging: no step
    s.track_editor_history(0, false);
    assert_eq!(s.editor_committed, Some(edit0.clone()));
    s.dispatch(Action::SaveAll);
    assert_eq!(s.frames[0].dirty_since, None);
    s.dispatch(Action::GotoFrame {
        current: 0,
        delta: 1,
    });
    assert_eq!(s.editor_path.as_deref(), Some(paths[1].as_path()));
    let before1 = s.frames[1].sc.settings.clone();
    let mut edit1 = before1.clone();
    edit1.brightness = 30.0;
    assert!(s.apply_editor_change(1, &before1, edit1.clone()));
    s.track_editor_history(1, false);
    s.dispatch(Action::UndoFrame {
        path: paths[0].clone(),
    }); // per-frame: b keeps its edit
    assert_eq!(
        (
            s.frames[0].sc.settings.brightness,
            s.frames[1].sc.settings.brightness
        ),
        (0.0, 30.0)
    );
    s.dispatch(Action::RedoFrame {
        path: paths[0].clone(),
    });
    assert_eq!(
        (
            s.frames[0].sc.settings.brightness,
            s.frames[1].sc.settings.brightness
        ),
        (20.0, 30.0)
    );
    s.dispatch(Action::GotoFrame {
        current: 1,
        delta: 1,
    });
    assert_eq!(s.editor_path.as_deref(), Some(paths[2].as_path()));
    s.dispatch(Action::GotoFrame {
        current: 2,
        delta: 1,
    }); // wraps to first
    assert_eq!(s.editor_path.as_deref(), Some(paths[0].as_path()));
    assert_eq!(s.sel_vec(), vec![0]);
    let _ = s.take_events();
    s.dispatch(Action::LeaveEditor);
    assert_eq!(s.view, View::Folder);
    assert_eq!(s.screen(), Screen::Roll);
    let ev = s.take_events();
    assert!(matches!(
        ev.last(),
        Some(SessionEvent::EditorClosed { reset: false })
    ));
    s.single_mode = true;
    s.open_editor(0, false);
    let _ = s.take_events();
    s.dispatch(Action::LeaveEditor); // lone image: back to Welcome
    assert!(s.frames.is_empty() && !s.single_mode && s.editor_path.is_none());
    assert_eq!(s.screen(), Screen::Welcome);
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::EditorClosed { reset: true }))
    );
    cleanup(dir);
}

#[test]
fn roll_info_propagates_metadata_and_crosstalk() {
    let dir = TempDir::new("roll-info");
    let mut s = session(&dir, &["a.tif", "b.tif", "c.tif"]);
    s.folder = Some(dir.to_path_buf());
    s.frames[2].sc.metadata.film_stock = "Ilford HP5".to_string();
    let metadata = FilmMetadata {
        film_stock: "Kodak Gold 200".into(),
        camera_make: "Canon".into(),
        camera_model: "AE-1".into(),
        ..Default::default()
    };
    let info = RollInfo {
        name: "Gold roll".into(),
        date: "2024-06-01".into(),
        metadata: metadata.clone(),
        ..Default::default()
    };
    let xt = crate::engine::presets::crosstalk_id_for_stock(&metadata.film_stock).unwrap();
    assert_eq!(xt, "kodak_gold_200");
    let _ = s.take_events();
    s.dispatch(Action::SaveRollInfo {
        dir: dir.to_path_buf(),
        info,
    });
    let saved = crate::engine::sidecar::load_roll_info(&dir).expect("roll.json persisted");
    assert!(dir.join("NLP").join("roll.json").is_file());
    assert_eq!(saved.metadata, metadata);
    assert_eq!(s.roll.info.as_ref().map(|i| &i.metadata), Some(&metadata));
    for i in [0, 1] {
        assert_eq!(s.frames[i].sc.metadata, metadata);
        assert_eq!(s.frames[i].sc.settings.crosstalk, xt);
    }
    assert_eq!(s.frames[2].sc.metadata.film_stock, "Ilford HP5"); // own details kept
    assert_eq!(s.frames[2].sc.settings.crosstalk, "");
    let ev = s.take_events();
    assert!(has_invalidate(&ev));
    assert!(ev.iter().any(
        |e| matches!(e, SessionEvent::ClearRollCover { dir: d } if d.as_path() == dir.path())
    ));
    cleanup(dir);
}

#[test]
fn choosing_bundled_film_stock_selects_crosstalk() {
    let dir = TempDir::new("stock-crosstalk");
    let mut s = session(&dir, &["a.tif"]);
    let metadata = FilmMetadata {
        film_stock: "Kodak Gold 200".into(),
        ..Default::default()
    };
    s.dispatch(Action::UpdateFrameMetadata {
        index: 0,
        metadata: metadata.clone(),
    });
    assert_eq!(s.frames[0].sc.metadata, metadata);
    assert_eq!(s.frames[0].sc.settings.crosstalk, "kodak_gold_200");
    assert!(has_invalidate(&s.take_events()));
    // A custom stock keeps the previously selected matrix.
    s.dispatch(Action::UpdateFrameMetadata {
        index: 0,
        metadata: FilmMetadata {
            film_stock: "Cinestill 800T".into(),
            ..Default::default()
        },
    });
    assert_eq!(s.frames[0].sc.settings.crosstalk, "kodak_gold_200");
    cleanup(dir);
}

#[test]
fn new_folder_waits_for_film_dialog_before_auto_convert() {
    let root = TempDir::new("first-open-dialog");
    let roll = root.join("roll");
    let config = root.join("config");
    std::fs::create_dir_all(&roll).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    let a = roll.join("a.tif");
    let b = roll.join("b.tif");
    crate::engine::testchart::write_synth_negative(&a, 0.0).unwrap();
    crate::engine::testchart::write_synth_negative(&b, 0.0).unwrap();
    let mut s = Session::open_with(Arc::new(|| {}), config, Some(roll.clone()));
    assert!(s.auto.awaiting_film_dialog);
    assert!(s.roll_snapshot().film_dialog_pending);
    assert_eq!(s.frames.len(), 2);
    let _ = s.take_events();

    // Proxies finish loading while the dialog is open, but nothing converts.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s
        .frames
        .iter()
        .any(|f| !matches!(f.proxy, ProxyState::Ready(_)))
    {
        assert!(std::time::Instant::now() < deadline, "proxy load timed out");
        s.tick(&[0, 1], false);
        let _ = s.take_events();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.set_time(1.0);
    s.tick(&[0, 1], false);
    assert!(s.frames.iter().all(|f| !f.sc.is_converted()));
    assert!(s.frames.iter().all(|f| f.auto == AutoConvert::On));
    assert!(!s.auto_busy() && s.auto.roll_pass == RollPass::Waiting);

    // Closing the dialog lets the queued auto conversion start.
    s.dispatch(Action::DismissFilmDialog);
    assert!(!s.auto.awaiting_film_dialog);
    assert!(!s.roll_snapshot().film_dialog_pending);
    assert!(
        s.frames
            .iter()
            .all(|f| f.auto == AutoConvert::Queued && f.convert_ticket.is_none())
    );
    s.tick(&[0, 1], false);
    assert!(
        s.frames.iter().all(|f| f.convert_ticket.is_some()),
        "auto conversion starts once the dialog closes"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while s.frames.iter().any(|f| !f.sc.is_converted()) {
        assert!(
            std::time::Instant::now() < deadline,
            "auto convert timed out"
        );
        s.set_time(s.time + 1.0);
        s.tick(&[0, 1], false);
        let _ = s.take_events();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cleanup(root);
}

#[test]
fn known_folder_with_sidecar_skips_film_dialog_gate() {
    let root = TempDir::new("known-folder");
    let roll = root.join("roll");
    let config = root.join("config");
    std::fs::create_dir_all(&roll).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    let path = roll.join("a.tif");
    crate::engine::testchart::write_synth_negative(&path, 0.0).unwrap();
    crate::engine::sidecar::save(&path, &crate::engine::sidecar::Sidecar::default()).unwrap();
    let mut s = Session::open_with(Arc::new(|| {}), config, Some(roll));
    assert_eq!(s.frames.len(), 1);
    assert!(!s.auto.awaiting_film_dialog);
    assert!(!s.roll_snapshot().film_dialog_pending);
    s.frames[0].proxy = ProxyState::Ready(Arc::new(src_image(4)));
    s.auto_queue(0);
    assert_eq!(s.frames[0].auto, AutoConvert::Queued);
    cleanup(root);
}

#[test]
fn converted_frame_base_is_fixed_on_crop() {
    let mut f = frame(&TempDir::new("base"), "a.tif");
    f.sc.analysis = Some(synthetic_analysis()); // base [0.85, 0.60, 0.40]
    assert_eq!(f.base_for(&src_image(4)), [0.85, 0.60, 0.40]);
    f.sc.settings.crop = [10.0, 10.0, 10.0, 10.0];
    f.sc.settings.straighten = 3.0;
    f.sc.settings.rotation = 1;
    // The analysis base stays fixed across crop, rotation and source size.
    assert_eq!(f.base_for(&src_image(4)), [0.85, 0.60, 0.40]);
    assert_eq!(f.base_for(&src_image(9)), [0.85, 0.60, 0.40]);
}

#[test]
fn conversion_tickets_and_source_change_headless() {
    let dir = TempDir::new("convert");
    let path_a = dir.join("a.tif");
    let path_b = dir.join("b.tif");
    crate::engine::testchart::write_synth_negative(&path_a, 0.0).unwrap();
    crate::engine::testchart::write_synth_negative(&path_b, 0.0).unwrap();
    let mut s = Session::headless();
    s.folder = Some(dir.to_path_buf());
    let mut fa = s.new_frame(path_a.clone());
    fa.proxy = ProxyState::Ready(Arc::new(jobs::load_proxy(&path_a).unwrap()));
    assert_eq!(fa.auto, AutoConvert::On);
    let mut fb = s.new_frame(path_b.clone());
    fb.proxy = ProxyState::Ready(Arc::new(src_image(4)));
    s.frames = vec![fa, fb];

    // Crop made while the conversion runs is kept: the detected geometry
    // only applies when the crop still matches the ticket's.
    let item = s.convert_item(0, false);
    s.frames[0].sc.settings.crop = [5.0, 6.0, 7.0, 8.0];
    s.frames[0].sc.settings.straighten = 2.0;
    let jobs::JobResult::Converted {
        mut frames,
        roll,
        errors,
        auto,
    } = jobs::convert(vec![item], false, true)
    else {
        panic!("expected Converted")
    };
    assert!(
        errors.is_empty(),
        "{:?}",
        errors.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
    assert_eq!(frames.len(), 1);
    assert!(frames[0].thumb.width <= THUMB_SIZE && frames[0].thumb.height <= THUMB_SIZE);
    frames[0].detected = Some(Detected {
        crop: [1.0, 1.0, 1.0, 1.0],
        straighten: 1.0,
    });
    s.on_converted(frames, roll, errors, auto);
    assert!(s.frames[0].sc.is_converted());
    assert_eq!(s.frames[0].sc.settings.crop, [5.0, 6.0, 7.0, 8.0]);
    assert_eq!(s.frames[0].sc.settings.straighten, 2.0);
    assert!(s.frames[0].convert_ticket.is_none());

    // Unconvert during conversion sticks and cancels the waiting export.
    s.frames[1].exporting = true;
    s.auto
        .export_waiting
        .push((path_b.clone(), dir.join("b.jpg"), ExportSettings::default()));
    s.export_progress.start(1);
    let item = s.convert_item(1, false);
    s.dispatch(Action::Unconvert { indices: vec![1] });
    assert!(s.frames[1].convert_ticket.is_none());
    s.on_converted(
        vec![converted_frame(&path_b, item.ticket, 3)],
        None,
        vec![],
        false,
    );
    assert!(!s.frames[1].sc.is_converted());
    assert!(s.auto.export_waiting.is_empty());
    assert!(!s.frames[1].exporting);
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 1));
    assert!(
        s.toasts
            .iter()
            .any(|t| t.error && t.text.contains("Cancelled the export"))
    );

    // An older conversion does not overwrite a newer one: the stale result
    // is dropped while the newer ticket is in flight, then the newer wins.
    let older = s.convert_item(1, false);
    let newer = s.convert_item(1, false);
    assert_ne!(older.ticket, newer.ticket);
    let mut stale = converted_frame(&path_b, older.ticket, 3);
    stale.analysis.base = [0.11, 0.22, 0.33];
    s.on_converted(vec![stale], None, vec![], false);
    assert!(!s.frames[1].sc.is_converted());
    assert_eq!(s.frames[1].convert_ticket.map(|t| t.id), Some(newer.ticket));
    let mut fresh = converted_frame(&path_b, newer.ticket, 3);
    fresh.analysis.base = [0.81, 0.61, 0.41];
    s.on_converted(vec![fresh], None, vec![], false);
    assert!(s.frames[1].sc.is_converted());
    assert_eq!(
        s.frames[1].sc.analysis.as_ref().map(|a| a.base),
        Some([0.81, 0.61, 0.41])
    );

    // Changing the roll source during an auto conversion requeues the frame
    // and drops the stale result that used the old source.
    s.frames[0].auto = AutoConvert::On;
    let item = s.convert_item(0, true);
    let _ = s.take_events();
    s.dispatch(Action::SetRollSource {
        source: Source::VueScanRaw,
    });
    assert_eq!(s.frames[0].sc.settings.source, Source::VueScanRaw);
    assert_eq!(
        s.frames[0].sc.settings.film_base,
        Source::VueScanRaw.default_film_base()
    );
    assert!(!s.frames[0].sc.is_converted());
    assert!(s.frames[0].convert_ticket.is_none());
    assert_eq!(s.frames[0].auto, AutoConvert::Queued);
    assert_eq!(s.auto.roll_pass, RollPass::Waiting);
    assert!(has_invalidate(&s.take_events()));
    s.on_converted(
        vec![converted_frame(&path_a, item.ticket, 3)],
        None,
        vec![],
        true,
    );
    assert!(!s.frames[0].sc.is_converted());
    assert_eq!(s.frames[0].sc.settings.source, Source::VueScanRaw);
    assert_eq!(s.frames[0].auto, AutoConvert::Queued);
    assert!(s.frames[0].convert_ticket.is_none());
    cleanup(dir);
}

#[test]
fn pick_cover_and_row_meta() {
    let frames = [
        (Flag::Reject, true),
        (Flag::Pick, true),
        (Flag::None, true),
        (Flag::None, true),
        (Flag::None, false),
        (Flag::Pick, false),
        (Flag::None, true),
    ];
    assert_eq!(pick_cover(&frames, 3), vec![1, 2, 3]); // pick first, then unflagged
    assert_eq!(pick_cover(&[(Flag::Pick, true); 5], 3), vec![0, 1, 3]); // picks spaced
    let frames2 = [
        (Flag::None, true),
        (Flag::Pick, true),
        (Flag::Reject, true),
        (Flag::None, true),
    ];
    let mut picked = vec![0, 1, 3];
    pick_leads(&mut picked, &frames2);
    assert_eq!(picked, vec![1, 0, 3]); // first pick leads
    let day = 86_400;
    for (secs, expected) in [
        (0, "Today"),
        (day - 1, "Today"),
        (day, "Yesterday"),
        (2 * day, "2 days ago"),
        (14 * day, "2 weeks ago"),
        (60 * day, "2 months ago"),
        (730 * day, "2 years ago"),
    ] {
        assert_eq!(time_ago(secs), expected, "{secs}s ago");
    }
    let now = 2_000_000_000;
    let summary = RollSummary {
        loaded: true,
        exists: true,
        count: 1,
        edited: Some(now - day),
        info: Some(RollInfo {
            date: "2024-06-01".into(),
            metadata: FilmMetadata {
                film_stock: "Kodak Gold 200".into(),
                camera_make: "Canon".into(),
                camera_model: "AE-1".into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    };
    assert_eq!(
        row_meta(&summary, now),
        "Kodak Gold 200 · Canon AE-1 · 2024-06-01 · 1 frame · Yesterday"
    );
    assert_eq!(
        row_meta(
            &RollSummary {
                count: 36,
                ..Default::default()
            },
            now
        ),
        "36 frames"
    );
}

#[test]
fn edit_transactions_preview_commit_and_cancel() {
    let dir = TempDir::new("edit-tx");
    let mut s = session(&dir, &["a.tif"]);
    let path = s.frames[0].path.clone();
    s.open_editor(0, false);
    let _ = s.take_events();

    // Begin -> multiple live previews -> Commit records a single undo step from baseline.
    s.dispatch(Action::BeginEdit { index: 0 });
    let mut mid = s.frames[0].sc.settings.clone();
    mid.brightness = 10.0;
    s.dispatch(Action::PreviewEdit {
        index: 0,
        settings: mid.clone(),
    });
    assert_eq!(s.frames[0].sc.settings.brightness, 10.0);
    // PreviewEdit does not push an undo step yet.
    assert!(!s.history_step(true));

    mid.brightness = 25.0;
    s.dispatch(Action::CommitEdit {
        index: 0,
        settings: mid,
    });
    assert_eq!(s.frames[0].sc.settings.brightness, 25.0);
    assert!(has_invalidate(&s.take_events()));
    // One undo returns straight to baseline (0.0), skipping the 10.0 preview.
    assert!(s.history_step_for(&path, true));
    assert_eq!(s.frames[0].sc.settings.brightness, 0.0);

    // Begin -> PreviewEdit -> CancelEdit restores baseline without recording undo.
    s.dispatch(Action::BeginEdit { index: 0 });
    let mut draft = s.frames[0].sc.settings.clone();
    draft.contrast = 33.0;
    s.dispatch(Action::PreviewEdit {
        index: 0,
        settings: draft,
    });
    assert_eq!(s.frames[0].sc.settings.contrast, 33.0);
    s.dispatch(Action::CancelEdit);
    assert_eq!(s.frames[0].sc.settings.contrast, 0.0);
    assert!(has_invalidate(&s.take_events()));
}

#[test]
fn history_limit_evicts_oldest_and_empty_stacks_are_noops() {
    let dir = TempDir::new("history-limit");
    let mut s = session(&dir, &["a.tif"]);
    let path_a = s.frames[0].path.clone();
    // Empty stacks: every step is a quiet no-op returning false.
    assert!(!s.history_step(true) && !s.history_step(false));
    assert!(!s.history_step_for(&path_a, true));
    assert!(!s.history_step_for(&path_a, false));
    s.record(&[]); // an empty step is not recorded
    assert!(!s.history_step(true));
    s.dispatch(Action::Undo);
    s.dispatch(Action::Redo);
    assert_eq!(s.frames[0].sc.settings.brightness, 0.0);
    // 205 recorded edits: only the newest 200 steps survive (LIMIT).
    for _ in 0..205 {
        s.record(&[0]);
        s.frames[0].sc.settings.brightness += 1.0;
    }
    assert_eq!(s.frames[0].sc.settings.brightness, 205.0);
    let mut undos = 0;
    while s.history_step(true) {
        undos += 1;
    }
    assert_eq!(undos, 200);
    assert_eq!(s.frames[0].sc.settings.brightness, 5.0); // oldest 5 evicted
    assert!(!s.history_step(true));
    let mut redos = 0;
    while s.history_step(false) {
        redos += 1;
    }
    assert_eq!(redos, 200);
    assert_eq!(s.frames[0].sc.settings.brightness, 205.0);
    assert!(!s.history_step(false));
}

#[test]
fn history_steps_for_gone_frames_are_clean_noops() {
    let dir = TempDir::new("history-gone");
    // Per-frame step whose frame left: entry consumed, no inverse pushed.
    let mut s = session(&dir, &["a.tif"]);
    let path = s.frames[0].path.clone();
    s.record(&[0]);
    s.frames[0].sc.settings.brightness = 9.0;
    s.frames.pop();
    assert!(!s.history_step_for(&path, true));
    assert!(!s.history_step(true) && !s.history_step(false));
    // Whole step whose frames left: nothing restored, nothing re-queued.
    let mut s = session(&dir, &["a.tif"]);
    s.record(&[0]);
    s.frames[0].sc.settings.brightness = 9.0;
    s.frames.pop();
    assert!(!s.history_step(true));
    assert!(!s.history_step(false) && !s.history_step(true));
}

#[test]
fn load_frames_and_close_to_projects_reset_frame_bound_state() {
    let dir = TempDir::new("load-reset");
    let dir2 = TempDir::new("load-reset-2");
    let mut s = session(&dir, &["a.tif", "b.tif"]);
    let paths: Vec<PathBuf> = s.frames.iter().map(|f| f.path.clone()).collect();
    s.selected.insert(0);
    s.selected.insert(1);
    s.active = Some(1);
    s.anchor = Some(0);
    s.editor_path = Some(paths[1].clone());
    s.editor_committed = Some(s.frames[1].sc.settings.clone());
    s.view = View::Editor;
    s.filter = GridFilter::Picks;
    s.convert_dialog = Some(ConvertDialog {
        targets: vec![0],
        as_roll: false,
        settings: Default::default(),
    });
    s.exposure_prompt = Some((Vec::new(), 1.5));
    s.export_targets = Some(vec![0]);
    s.roll.dialog = Some(RollDialog {
        dir: dir.to_path_buf(),
        info: RollInfo::default(),
        new: false,
        source: None,
    });
    s.record(&[0]);
    s.frames[0].dirty_since = Some(s.time);
    s.auto.queued_since = Some(1.0);
    s.auto.roll_pass = RollPass::Running;
    s.auto.exposure_note = Some(2.0);
    s.auto.progress.start(2);
    s.auto.read_failures.push("a.tif".into());
    s.auto.export_waiting.push((
        paths[0].clone(),
        dir.join("out.jpg"),
        ExportSettings::default(),
    ));
    s.export_progress.start(1);
    let _ = s.take_events();
    s.load_frames(vec![dir2.join("x.tif"), dir2.join("y.tif")], &dir2);
    assert_eq!(s.frames.len(), 2);
    assert_eq!(s.frames[0].path, dir2.join("x.tif"));
    assert_eq!(s.frames[1].path, dir2.join("y.tif"));
    assert!(s.selected.is_empty() && s.active.is_none() && s.anchor.is_none());
    assert!(s.editor_path.is_none() && s.editor_committed.is_none());
    assert_eq!(s.view, View::Folder);
    assert_eq!(s.filter, GridFilter::All);
    assert!(s.convert_dialog.is_none() && s.exposure_prompt.is_none());
    assert!(s.export_targets.is_none() && s.roll.dialog.is_none());
    assert!(!s.history_step(true) && !s.history_step(false));
    assert!(s.auto.queued_since.is_none());
    assert_eq!(s.auto.roll_pass, RollPass::Waiting);
    assert!(s.auto.exposure_note.is_none() && s.auto.read_failures.is_empty());
    assert!(s.auto.export_waiting.is_empty());
    assert_eq!((s.auto.progress.total, s.auto.progress.done), (0, 0));
    // The waiting export was counted out, so its bar has ended.
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 1));
    assert!(!s.export_progress.running());
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::ClearAllFrameTextures))
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::EditorClosed { reset: true }))
    );
    // Closing to Projects makes the same reset, history and auto included.
    let path_x = s.frames[0].path.clone();
    s.selected.insert(0);
    s.active = Some(0);
    s.anchor = Some(0);
    s.editor_path = Some(path_x.clone());
    s.editor_committed = Some(s.frames[0].sc.settings.clone());
    s.record(&[0]);
    s.auto.queued_since = Some(3.0);
    s.auto.roll_pass = RollPass::Running;
    s.auto.exposure_note = Some(1.0);
    s.auto.read_failures.push("x.tif".into());
    s.auto
        .export_waiting
        .push((path_x, dir2.join("out.jpg"), ExportSettings::default()));
    s.export_progress.start(1);
    s.defaults.projects.push(dir2.to_path_buf());
    s.single_mode = true;
    let _ = s.take_events();
    s.dispatch(Action::CloseToProjects);
    assert!(s.frames.is_empty());
    assert!(s.selected.is_empty() && s.active.is_none() && s.anchor.is_none());
    assert!(s.editor_path.is_none() && s.editor_committed.is_none());
    assert!(!s.single_mode);
    assert!(!s.history_step(true) && !s.history_step(false));
    assert!(s.auto.queued_since.is_none());
    assert_eq!(s.auto.roll_pass, RollPass::Waiting);
    assert!(s.auto.exposure_note.is_none() && s.auto.read_failures.is_empty());
    assert!(s.auto.export_waiting.is_empty());
    assert_eq!((s.auto.progress.total, s.auto.progress.done), (0, 0));
    // The finished load batch was reset by `start`, then counted out again.
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 1));
    assert_eq!(s.screen(), Screen::Projects);
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::EditorClosed { reset: true }))
    );
    cleanup(dir);
    cleanup(dir2);
}

#[test]
fn leave_editor_single_mode_clears_anchor() {
    let dir = TempDir::new("leave-single");
    let mut s = session(&dir, &["a.tif", "b.tif"]);
    s.single_mode = true;
    s.selected.insert(0);
    s.active = Some(0);
    s.anchor = Some(0);
    s.editor_path = Some(s.frames[0].path.clone());
    s.editor_committed = Some(s.frames[0].sc.settings.clone());
    s.view = View::Editor;
    let _ = s.take_events();
    s.dispatch(Action::LeaveEditor);
    assert!(s.frames.is_empty());
    assert!(s.selected.is_empty() && s.active.is_none() && s.anchor.is_none());
    assert!(!s.single_mode);
    assert!(s.editor_path.is_none() && s.editor_committed.is_none());
    assert_eq!(s.screen(), Screen::Welcome);
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::EditorClosed { reset: true }))
    );
    cleanup(dir);
}

#[test]
fn open_editor_retry_reloads_only_when_asked() {
    let dir = TempDir::new("editor-retry");
    let mut s = session(&dir, &["a.tif", "b.tif"]);
    let paths: Vec<PathBuf> = s.frames.iter().map(|f| f.path.clone()).collect();
    let committed0 = s.frames[0].sc.settings.clone();
    s.open_editor(0, false);
    let ev = s.take_events();
    assert!(ev.iter().any(
        |e| matches!(e, SessionEvent::EditorOpened { path, retry_load: false } if path == &paths[0])
    ));
    s.open_editor(0, false); // same frame, no retry asked: no reopen
    let ev = s.take_events();
    assert!(
        !ev.iter()
            .any(|e| matches!(e, SessionEvent::EditorOpened { .. }))
    );
    s.open_editor(0, true); // same frame, retry asked: reload the preview
    let ev = s.take_events();
    assert!(ev.iter().any(
        |e| matches!(e, SessionEvent::EditorOpened { path, retry_load: true } if path == &paths[0])
    ));
    assert_eq!(s.editor_committed, Some(committed0));
    assert_eq!(s.active, Some(0));
    assert_eq!(s.sel_vec(), vec![0]);
    s.open_editor(1, true); // a different frame opens fresh, not as a retry
    let ev = s.take_events();
    assert!(ev.iter().any(
        |e| matches!(e, SessionEvent::EditorOpened { path, retry_load: false } if path == &paths[1])
    ));
    assert_eq!(s.editor_path.as_deref(), Some(paths[1].as_path()));
    s.debug_assert_invariants();
}

#[test]
fn goto_frame_with_fewer_than_two_frames_is_a_noop() {
    let mut empty = Session::headless();
    empty.dispatch(Action::GotoFrame {
        current: 0,
        delta: 1,
    });
    empty.dispatch(Action::GotoFrame {
        current: 5,
        delta: -1,
    });
    assert!(empty.frames.is_empty() && empty.editor_path.is_none());
    empty.debug_assert_invariants();
    let dir2 = TempDir::new("goto-one");
    let mut s = session(&dir2, &["a.tif"]);
    let path = s.frames[0].path.clone();
    s.view = View::Editor;
    s.editor_path = Some(path.clone());
    s.editor_committed = Some(s.frames[0].sc.settings.clone());
    s.selected.insert(0);
    s.active = Some(0);
    s.anchor = Some(0);
    for delta in [1, -1, 0, 7] {
        s.dispatch(Action::GotoFrame { current: 0, delta });
        assert_eq!(s.editor_path.as_deref(), Some(path.as_path()));
        assert_eq!(s.sel_vec(), vec![0]);
        assert_eq!(s.active, Some(0));
        assert_eq!(s.view, View::Editor);
    }
    // With a second frame the same dispatch does move (and wraps).
    s.frames.push(frame(&dir2, "b.tif"));
    s.dispatch(Action::GotoFrame {
        current: 0,
        delta: 1,
    });
    assert_eq!(s.editor_path.as_deref(), Some(s.frames[1].path.as_path()));
    assert_eq!(s.sel_vec(), vec![1]);
    cleanup(dir2);
}

#[test]
fn export_dialog_empty_is_noop_and_duplicate_exporting_is_skipped() {
    let dir = TempDir::new("export-dup");
    let mut s = session(&dir, &["a.tif", "b.tif"]);
    for f in &mut s.frames {
        f.sc.analysis = Some(synthetic_analysis());
    }
    s.dispatch(Action::OpenExportDialog {
        targets: Vec::new(),
    });
    assert!(s.export_targets.is_none());
    s.dispatch(Action::OpenExportDialog { targets: vec![0] });
    assert_eq!(s.export_targets, Some(vec![0]));
    s.dispatch(Action::OpenExportDialog {
        targets: Vec::new(),
    }); // empty never clears
    assert_eq!(s.export_targets, Some(vec![0]));
    s.dispatch(Action::ConfirmExport {
        targets: vec![0, 0],
        settings: ExportSettings::default(),
    });
    assert!(s.export_targets.is_none());
    assert!(s.frames[0].exporting && !s.frames[1].exporting);
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 0));
    assert_eq!(s.exports_running, 1);
    assert!(s.export_queue.is_empty());
    s.dispatch(Action::ConfirmExport {
        targets: vec![0],
        settings: ExportSettings::default(),
    }); // already exporting: skipped, not counted again
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 0));
    assert_eq!(s.exports_running, 1);
    cleanup(dir);
}

#[test]
fn share_export_reports_files_and_suppresses_export_toast() {
    let dir = TempDir::new("share");
    let mut s = session(&dir, &["a.tif"]);
    s.frames[0].sc.analysis = Some(synthetic_analysis());
    let src = s.frames[0].path.clone();
    let out = dir.join("a.jpg");
    s.dispatch(Action::ShareExport {
        targets: vec![0],
        settings: ExportSettings::default(),
    });
    assert!(s.share.is_some());
    assert_eq!(s.exports_running, 1);
    assert!(s.export_queue.is_empty());
    // A second share while the first is running is refused without queueing.
    s.take_events();
    s.dispatch(Action::ShareExport {
        targets: vec![0],
        settings: ExportSettings::default(),
    });
    let refused = s.take_events();
    assert!(refused.iter().any(|e| matches!(
        e,
        SessionEvent::ShareExported { paths, error: Some(_) } if paths.is_empty()
    )));
    assert!(s.finish_share_frame(&src, &Ok(out.clone())));
    assert!(s.share.is_none());
    let events = s.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        SessionEvent::ShareExported { paths, error: None } if paths == &vec![out.clone()]
    )));
    assert!(s.toasts.iter().all(|t| !t.text.starts_with("Exported")));
    cleanup(dir);
}

#[test]
fn share_export_refuses_when_nothing_starts() {
    let dir = TempDir::new("share-busy");
    let mut s = session(&dir, &["a.tif"]);
    s.frames[0].exporting = true;
    s.dispatch(Action::ShareExport {
        targets: vec![0],
        settings: ExportSettings::default(),
    });
    assert!(s.share.is_none());
    let events = s.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        SessionEvent::ShareExported { paths, error: Some(_) } if paths.is_empty()
    )));
    assert!(
        s.toasts
            .iter()
            .any(|t| t.error && t.text.contains("Export failed"))
    );
    cleanup(dir);
}

#[test]
fn pump_exports_counts_out_gone_frames() {
    let dir = TempDir::new("export-pump");
    let mut s = session(&dir, &["a.tif"]);
    let present = s.frames[0].path.clone();
    s.export_progress.start(2);
    s.export_queue.push_back((
        dir.join("gone.tif"),
        dir.join("gone.jpg"),
        ExportSettings::default(),
    ));
    s.export_queue
        .push_back((present, dir.join("a.jpg"), ExportSettings::default()));
    s.pump_exports();
    assert!(s.export_queue.is_empty());
    assert_eq!((s.export_progress.total, s.export_progress.done), (2, 1));
    assert!(s.export_progress.running());
    assert_eq!(s.exports_running, 1);
    let mut s = session(&dir, &["a.tif"]);
    s.export_progress.start(1);
    s.export_queue.push_back((
        dir.join("gone.tif"),
        dir.join("gone.jpg"),
        ExportSettings::default(),
    ));
    s.pump_exports();
    assert!(s.export_queue.is_empty());
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 1));
    assert!(!s.export_progress.running());
    assert_eq!(s.exports_running, 0);
}

#[test]
fn flush_waiting_exports_routes_by_frame_state() {
    let dir = TempDir::new("export-flush");
    let mut s = session(&dir, &["conv.tif", "failed.tif", "pending.tif"]);
    let paths: Vec<PathBuf> = s.frames.iter().map(|f| f.path.clone()).collect();
    s.frames[0].sc.analysis = Some(synthetic_analysis());
    s.frames[0].exporting = true;
    s.frames[1].proxy = ProxyState::Failed("boom".into());
    s.frames[1].exporting = true;
    s.frames[2].proxy = ProxyState::Ready(Arc::new(src_image(2)));
    s.frames[2].exporting = true;
    let ex = ExportSettings::default();
    s.auto
        .export_waiting
        .push((paths[0].clone(), dir.join("conv.jpg"), ex.clone()));
    s.auto
        .export_waiting
        .push((paths[1].clone(), dir.join("failed.jpg"), ex.clone()));
    s.auto
        .export_waiting
        .push((paths[2].clone(), dir.join("pending.jpg"), ex.clone()));
    s.auto
        .export_waiting
        .push((dir.join("gone.tif"), dir.join("gone.jpg"), ex));
    s.export_progress.start(4);
    s.flush_waiting_exports();
    // Only the still-unconverted frame keeps waiting.
    assert_eq!(s.auto.export_waiting.len(), 1);
    assert_eq!(s.auto.export_waiting[0].0, paths[2]);
    assert!(s.frames[0].exporting); // converted: handed to the pool
    assert_eq!(s.exports_running, 1);
    assert!(s.export_queue.is_empty());
    assert!(!s.frames[1].exporting); // failed read: counted out
    assert!(s.frames[2].exporting);
    // Failed + gone counted out; converted still in flight; pending waiting.
    assert_eq!((s.export_progress.total, s.export_progress.done), (4, 2));
}

#[test]
fn stale_conversion_cancels_waiting_exports_unless_requeued() {
    let dir = TempDir::new("export-stale");
    let mut s = session(&dir, &["a.tif"]);
    let path = s.frames[0].path.clone();
    s.frames[0].auto = AutoConvert::Off;
    s.frames[0].exporting = true;
    s.auto
        .export_waiting
        .push((path.clone(), dir.join("a.jpg"), ExportSettings::default()));
    s.export_progress.start(1);
    s.frames[0].convert_ticket = Some(ticket(42)); // newer work in flight
    s.stale_conversion(0);
    assert_eq!(s.auto.export_waiting.len(), 1);
    assert!(s.frames[0].exporting);
    assert_eq!(s.export_progress.done, 0);
    s.frames[0].convert_ticket = None;
    s.stale_conversion(0);
    assert!(s.auto.export_waiting.is_empty());
    assert!(!s.frames[0].exporting);
    assert_eq!((s.export_progress.total, s.export_progress.done), (1, 1));
    assert!(
        s.toasts
            .iter()
            .any(|t| t.error && t.text.contains("Cancelled the export"))
    );
    // An automatically-converting frame re-queues instead of cancelling.
    let mut s = session(&dir, &["b.tif"]);
    let path = s.frames[0].path.clone();
    assert_eq!(s.frames[0].auto, AutoConvert::On);
    s.frames[0].proxy = ProxyState::Ready(Arc::new(src_image(2)));
    s.frames[0].exporting = true;
    s.auto
        .export_waiting
        .push((path, dir.join("b.jpg"), ExportSettings::default()));
    s.export_progress.start(1);
    s.stale_conversion(0);
    assert_eq!(s.frames[0].auto, AutoConvert::Queued);
    assert_eq!(s.auto.export_waiting.len(), 1);
    assert!(s.frames[0].exporting);
    assert_eq!(s.export_progress.done, 0);
}

#[test]
fn on_converted_mixed_valid_stale_and_error_tickets() {
    let dir = TempDir::new("converted-mixed");
    let mut s = session(&dir, &["a.tif", "b.tif", "c.tif", "d.tif", "e.tif"]);
    let paths: Vec<PathBuf> = s.frames.iter().map(|f| f.path.clone()).collect();
    s.frames[0].convert_ticket = Some(ticket(101)); // valid
    s.frames[1].convert_ticket = Some(ticket(999)); // newer ticket: stale result
    s.frames[2].convert_ticket = Some(ticket(201)); // error for old ticket 200
    s.frames[3].convert_ticket = Some(ticket(300)); // error, proxy already Ready
    s.frames[3].proxy = ProxyState::Ready(Arc::new(src_image(7)));
    s.frames[4].convert_ticket = Some(ticket(400)); // valid, proxy already Ready
    s.frames[4].proxy = ProxyState::Ready(Arc::new(src_image(7)));
    let frames = vec![
        converted_frame(&paths[0], 101, 3),
        converted_frame(&paths[1], 102, 4),
        converted_frame(&paths[4], 400, 9),
    ];
    let errors = vec![
        jobs::ConvertError {
            path: paths[2].clone(),
            ticket: 200,
            message: "boom c".into(),
        },
        jobs::ConvertError {
            path: paths[3].clone(),
            ticket: 300,
            message: "boom d".into(),
        },
    ];
    s.auto.progress.start(5);
    s.on_converted(frames, None, errors, false);
    assert_eq!((s.auto.progress.total, s.auto.progress.done), (5, 5));
    // Valid ticket: applied, ticket consumed, proxy refreshed.
    assert!(s.frames[0].sc.analysis.is_some());
    assert!(s.frames[0].convert_ticket.is_none());
    assert_eq!(s.frames[0].proxy().map(|p| p.width), Some(3));
    // Stale ticket: analysis not applied and the newer ticket survives;
    // the returned proxy image is still adopted.
    assert!(s.frames[1].sc.analysis.is_none());
    assert_eq!(s.frames[1].convert_ticket.map(|t| t.id), Some(999));
    assert_eq!(s.frames[1].proxy().map(|p| p.width), Some(4));
    // Error for an old ticket: newer ticket kept, proxy marked failed.
    assert_eq!(s.frames[2].convert_ticket.map(|t| t.id), Some(201));
    assert!(matches!(&s.frames[2].proxy, ProxyState::Failed(m) if m == "boom c"));
    assert!(s.frames[2].sc.analysis.is_none());
    // Error for the live ticket: ticket consumed, Ready proxy untouched.
    assert!(s.frames[3].convert_ticket.is_none());
    assert_eq!(s.frames[3].proxy().map(|p| p.width), Some(7));
    assert!(s.frames[3].sc.analysis.is_none());
    // Valid ticket with a Ready proxy: analysis applied, proxy untouched.
    assert!(s.frames[4].sc.analysis.is_some());
    assert!(s.frames[4].convert_ticket.is_none());
    assert_eq!(s.frames[4].proxy().map(|p| p.width), Some(7));
    assert!(s.toasts.iter().any(|t| t.error && t.text == "boom c"));
    assert!(s.toasts.iter().any(|t| t.error && t.text == "boom d"));
    assert!(
        s.toasts
            .iter()
            .any(|t| !t.error && t.text == "Converted 2 frame(s)")
    );
    cleanup(dir);
}

#[test]
fn projects_snapshot_carries_summaries_and_covers() {
    let mut session = Session::headless();
    let a = PathBuf::from("wire/projects/a");
    let b = PathBuf::from("wire/projects/b");
    session.defaults.projects = vec![a.clone(), b.clone()];
    session
        .roll
        .summaries
        .insert(a.clone(), RollSummary::default());
    session.roll.set_summary(&a, true, None, 4, Some(7));
    let cover = session
        .images
        .insert_rgb(RenderedImage::from_linear_rgb(&[[1.0, 0.0, 0.0]], 1, 1));
    session.set_covers(&a, vec![cover]);

    let snap = session.roll_snapshot();
    assert_eq!(snap.projects.len(), 2, "saved order is preserved");
    assert_eq!(snap.projects[0].dir, a);
    let summary = snap.projects[0].summary.as_ref().expect("summary loaded");
    assert_eq!(
        (summary.count, summary.edited, summary.loaded),
        (4, Some(7), true)
    );
    assert_eq!(snap.projects[0].cover_ids, vec![cover]);
    assert!(snap.projects[1].summary.is_none(), "unloaded row");
    assert!(snap.projects[1].cover_ids.is_empty());
    assert_eq!(
        snap.defaults,
        session.defaults_summary(),
        "dialogs get the persisted defaults"
    );
}

#[test]
fn replaced_thumbnails_release_their_predecessors() {
    let mut session = Session::headless();
    let path = PathBuf::from("wire/roll/thumb.tif");
    let frame = session.new_frame(path.clone());
    session.frames.push(frame);
    let tx = session.jobs.sender();

    for level in [0.5f32, 0.25] {
        tx.send(JobResult::ThumbRendered {
            path: path.clone(),
            negative: false,
            image: RenderedImage::from_linear_rgb(&[[level, level, level]], 1, 1),
        })
        .unwrap();
        session.tick(&[0], false);
    }

    let live = session.frames[0].thumb_id.expect("second thumb installed");
    assert!(
        session.images.get_rgb(live).is_some(),
        "the installed thumb stays"
    );
    let reported = session.frame_summary(0).unwrap().thumb_id.unwrap();
    assert_eq!(reported, live);
    assert!(
        session.images.get_rgb(reported).is_some(),
        "a snapshot's thumb id is always fetchable"
    );
    assert_eq!(
        session.images.len(),
        1,
        "the thumb it replaced was released"
    );

    // Showing the negative thumb, then clearing it, releases the print thumb's
    // negative too.
    tx.send(JobResult::ThumbRendered {
        path: path.clone(),
        negative: true,
        image: RenderedImage::from_linear_rgb(&[[0.0, 0.0, 0.5]], 1, 1),
    })
    .unwrap();
    session.tick(&[0], true);
    let negative = session.frames[0].thumb_neg_id.expect("negative installed");
    assert!(session.images.get_rgb(negative).is_some());
    assert_eq!(session.images.len(), 2);
}

#[test]
fn cover_sets_release_their_predecessors() {
    let mut session = Session::headless();
    let tmp = TempDir::new("covers");
    let dir = tmp.path().to_path_buf();
    let a = session
        .images
        .insert_rgb(RenderedImage::from_linear_rgb(&[[1.0, 0.0, 0.0]], 1, 1));
    let b = session
        .images
        .insert_rgb(RenderedImage::from_linear_rgb(&[[0.0, 1.0, 0.0]], 1, 1));
    session.set_covers(&dir, vec![a]);
    session.set_covers(&dir, vec![b]);
    assert!(session.images.get_rgb(a).is_none(), "old cover released");
    assert!(session.images.get_rgb(b).is_some());
    session.clear_covers(&dir);
    assert!(
        session.images.get_rgb(b).is_none(),
        "cleared cover released"
    );
    assert!(session.covers.is_empty());

    let c = session
        .images
        .insert_rgb(RenderedImage::from_linear_rgb(&[[0.0, 0.0, 1.0]], 1, 1));
    session.set_covers(&dir, vec![c]);
    session.clear_all_covers();
    assert!(session.images.get_rgb(c).is_none());
    assert!(session.covers.is_empty());
}

#[test]
fn tick_bumps_revision_while_work_is_pending() {
    let mut session = Session::headless();
    let idle = session.revision();
    session.tick(&[], false);
    assert_eq!(session.revision(), idle, "an idle tick changes nothing");
    // A job in flight is the state that emits no event yet changes the
    // snapshot (`busy`, a proxy switching to Loading).
    session.jobs.active.fetch_add(1, Ordering::Relaxed);
    session.tick(&[], false);
    session.jobs.active.fetch_sub(1, Ordering::Relaxed);
    assert!(
        session.revision() > idle,
        "a busy tick bumps the revision, event or not"
    );
}

/// A panic in any tick step before autosave still saves dirty frames and re-raises.
#[test]
fn tick_step_panic_still_autosaves_and_resumes_panic() {
    for name in [
        "poll_jobs",
        "pump_thumbs",
        "pump_proxies",
        "pump_exports",
        "auto_tick",
        "render_thumbs",
        "render_negative_thumbs",
    ] {
        let dir = TempDir::new("tick-panic");
        let mut s = session(&dir, &["a.tif"]);
        s.mark_frame_dirty(0);
        s.set_time(10.0);
        let _hook = super::tick::PanicStep::arm(name);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.tick(&[], false);
        }));
        assert!(panicked.is_err(), "{name} must still panic");
        assert_eq!(s.frames[0].dirty_since, None, "{name}: autosave skipped");
        cleanup(dir);
    }
}

#[test]
fn toasts_expire_on_the_session_clock() {
    let mut session = Session::headless();
    session.set_time(10.0);
    session.toast("Saved", false);
    assert_eq!(session.toasts.len(), 1);
    assert_eq!(session.toasts[0].until, 14.0);
    session.set_time(13.9);
    session.tick(&[], false);
    assert_eq!(session.toasts.len(), 1, "still live before the deadline");
    session.set_time(14.0);
    let before = session.revision();
    session.tick(&[], false);
    assert!(session.toasts.is_empty(), "expired toast is dropped");
    assert!(session.revision() > before, "dropping bumps the revision");
}

#[test]
fn dispatch_prunes_expired_toasts() {
    let mut session = Session::headless();
    session.set_time(1.0);
    session.toast("Oops", true);
    assert_eq!(session.toasts.len(), 1);
    session.set_time(9.0);
    session.dispatch(Action::SaveAll);
    assert!(session.toasts.is_empty());
}

/// A front end other than the desktop app (a SwiftUI shell behind an FFI
/// boundary) owns the session inside a mutex and calls it from a job thread.
#[test]
fn session_is_send_and_static() {
    fn assert_send_static<T: Send + 'static>() {}
    assert_send_static::<Session>();
    assert_send_static::<super::Action>();
    assert_send_static::<super::SessionEvent>();
}

#[test]
fn quicklook_renders_only_from_a_loaded_proxy() {
    let mut session = Session::headless();
    let path = TempDir::new("quicklook").join("a.tif");
    session.frames.push(session.new_frame(path));
    assert!(session.quicklook_image(0).is_none(), "no proxy yet");
    session.frames[0].proxy = ProxyState::Ready(Arc::new(src_image(4)));
    let img = session.quicklook_image(0).expect("proxy loaded");
    assert_eq!((img.width, img.height, img.rgb.len()), (4, 1, 12));
    assert!(session.quicklook_image(9).is_none(), "no such frame");
}

#[test]
#[should_panic(expected = "RenderedImage::from_linear_rgb: 2x2 image needs 4 pixels")]
fn rendered_image_rejects_dimension_mismatch() {
    let _ = RenderedImage::from_linear_rgb(&[[0.0; 3]; 3], 2, 2);
}

#[test]
#[should_panic(expected = "RgbaImage::new: 2x2 RGBA image needs 16 bytes")]
fn rgba_image_rejects_buffer_mismatch() {
    let _ = super::RgbaImage::new(2, 2, vec![0; 15]);
}

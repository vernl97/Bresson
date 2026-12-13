//! Headless Session tests: routing, filters, batch/editor history, roll info, conversion.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::jobs;
use super::types::{ConvertTicket, THUMB_SIZE};
use super::{
    Action, AutoConvert, ConvertDialog, Frame, GridFilter, ProxyState, RollDialog, RollPass,
    RollSummary, Screen, Session, SessionEvent, View, pick_cover, pick_leads, row_meta, time_ago,
};
use crate::engine::settings::{FilmMetadata, Source};
use crate::engine::sidecar::{Flag, RollInfo};

fn fake_dir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("nlp-session-{tag}-{}", std::process::id()))
}
fn make_dir(tag: &str) -> PathBuf {
    let dir = fake_dir(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn cleanup(dir: &Path) {
    crate::engine::sidecar::flush();
    let _ = std::fs::remove_dir_all(dir);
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

#[test]
fn screen_routing_and_modal_state() {
    let dir = fake_dir("screen");
    let mut s = Session::headless();
    assert!(s.screen() == Screen::Welcome && !s.has_modal());
    s.defaults.projects.push(dir.join("roll-a"));
    s.show_projects();
    assert_eq!(s.screen(), Screen::Projects);
    s.folder = Some(dir.clone());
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
        dir: dir.clone(),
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
    let dir = fake_dir("filter");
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
    s.dispatch(Action::SetFilter(GridFilter::Picks));
    assert_eq!(s.filter, GridFilter::Picks);
    assert_eq!(s.export_scope(), vec![0]);
    assert_eq!(s.rejects_skipped(), 0);
    assert_eq!(s.export_label(), "Export picks");
    s.dispatch(Action::SetFilter(GridFilter::Rejected));
    assert_eq!(s.export_scope(), Vec::<usize>::new());
    assert_eq!(s.rejects_skipped(), 1);
    assert_eq!(s.export_label(), "Export");
    s.selected.insert(2); // selection wins, rejected included
    assert_eq!(s.export_scope(), vec![2]);
    assert_eq!(s.rejects_skipped(), 0);
    assert_eq!(s.export_label(), "Export 1");
    s.selected.clear();
    s.dispatch(Action::SetFilter(GridFilter::All));
    s.set_flag(&[2], Flag::None);
    assert_eq!(s.export_label(), "Export all"); // only when nothing skipped
    s.frames[1].sc.flag = Flag::Pick;
    s.dispatch(Action::SetFilter(GridFilter::Picks));
    s.selected.insert(0);
    s.active = Some(0);
    let _ = s.take_events();
    s.dispatch(Action::FlagSelection(Flag::Reject)); // hides frame 0 under Picks
    assert_eq!(s.frames[0].sc.flag, Flag::Reject);
    assert_eq!(s.sel_vec(), vec![1]);
    assert_eq!(s.active, Some(1));
    let ev = s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::ScrollGridTo(1)))
    );
    s.dispatch(Action::FlagSelection(Flag::None)); // last shown pick: nowhere to move
    assert!(s.selected.is_empty() && s.active.is_none());
    let ev = s.take_events();
    assert!(
        !ev.iter()
            .any(|e| matches!(e, SessionEvent::ScrollGridTo(_)))
    );
}

#[test]
fn batch_copy_paste_rotate_and_undo_redo_dispatch() {
    let dir = fake_dir("batch");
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
    s.dispatch(Action::PasteSettingsTo(vec![1, 2]));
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
    let dir = make_dir("editor");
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
    s.dispatch(Action::UndoFrame(paths[0].clone())); // per-frame: b keeps its edit
    assert_eq!(
        (
            s.frames[0].sc.settings.brightness,
            s.frames[1].sc.settings.brightness
        ),
        (0.0, 30.0)
    );
    s.dispatch(Action::RedoFrame(paths[0].clone()));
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
    cleanup(&dir);
}

#[test]
fn roll_info_propagates_metadata_and_crosstalk() {
    let dir = make_dir("roll-info");
    let mut s = session(&dir, &["a.tif", "b.tif", "c.tif"]);
    s.folder = Some(dir.clone());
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
        dir: dir.clone(),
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
    assert!(
        ev.iter()
            .any(|e| matches!(e, SessionEvent::ClearRollCover { dir: d } if d == &dir))
    );
    cleanup(&dir);
}

#[test]
fn conversion_tickets_and_source_change_headless() {
    let dir = make_dir("convert");
    let path = dir.join("a.tif");
    crate::cli::synth_negative(&path, 0.0).unwrap();
    let mut s = Session::headless();
    s.folder = Some(dir.clone());
    let mut f = s.new_frame(path.clone());
    f.proxy = ProxyState::Ready(Arc::new(jobs::load_proxy(&path).unwrap()));
    assert_eq!(f.auto, AutoConvert::On);
    s.frames.push(f);
    let item = s.convert_item(0, true);
    let ticket = item.ticket;
    assert_eq!(s.frames[0].convert_ticket.map(|t| t.id), Some(ticket));
    let jobs::JobResult::Converted {
        frames,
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
    s.frames[0].convert_ticket = None; // ticket moved on: result is stale
    s.on_converted(frames, roll, errors, auto);
    assert!(!s.frames[0].sc.is_converted());
    assert_eq!(s.frames[0].auto, AutoConvert::Queued);
    s.frames[0].auto = AutoConvert::Off;
    s.frames[0].convert_ticket = Some(ConvertTicket {
        id: ticket + 1000,
        crop: [0.0; 4],
        straighten: 0.0,
        auto: true,
    });
    let _ = s.take_events();
    s.dispatch(Action::SetRollSource(Source::VueScanRaw));
    assert_eq!(s.frames[0].sc.settings.source, Source::VueScanRaw);
    assert_eq!(
        s.frames[0].sc.settings.film_base,
        Source::VueScanRaw.default_film_base()
    );
    assert!(s.frames[0].convert_ticket.is_none());
    assert_eq!(s.frames[0].auto, AutoConvert::Queued);
    assert_eq!(s.auto.roll_pass, RollPass::Waiting);
    let ev = s.take_events();
    assert!(has_invalidate(&ev));
    cleanup(&dir);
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

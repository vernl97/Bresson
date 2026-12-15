#[test]
fn stored_point_sliders_load_as_whites_and_blacks() {
    let json = r#"{"settings": {"white_clip": 50.0, "black_clip": 0.0}}"#;
    let frame = super::parse(json).unwrap();
    assert!((frame.settings.whites - 71.43).abs() < 0.01);
    let defaults = super::defaults::parse_defaults(json).unwrap();
    assert!((defaults.settings.whites - 71.43).abs() < 0.01);
}

use super::*;

#[test]
fn forgetting_a_project_clears_last_folder() {
    let mut d = Defaults {
        projects: vec![PathBuf::from("/a"), PathBuf::from("/b")],
        last_folder: Some(PathBuf::from("/a")),
        ..Default::default()
    };
    forget_project(&mut d, Path::new("/b"));
    assert_eq!(d.projects, vec![PathBuf::from("/a")]);
    assert_eq!(d.last_folder, Some(PathBuf::from("/a")));
    forget_project(&mut d, Path::new("/a"));
    assert!(d.projects.is_empty());
    assert_eq!(d.last_folder, None);
}

#[test]
fn relocating_a_project_keeps_its_place() {
    let mut d = Defaults {
        projects: vec![
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/c"),
        ],
        last_folder: Some(PathBuf::from("/b")),
        ..Default::default()
    };
    relocate_project(&mut d, Path::new("/b"), Path::new("/moved"));
    assert_eq!(
        d.projects,
        vec![
            PathBuf::from("/a"),
            PathBuf::from("/moved"),
            PathBuf::from("/c"),
        ]
    );
    assert_eq!(d.last_folder, Some(PathBuf::from("/moved")));
    // Pointing it at a roll already listed leaves one entry.
    relocate_project(&mut d, Path::new("/moved"), Path::new("/c"));
    assert_eq!(d.projects, vec![PathBuf::from("/a"), PathBuf::from("/c")]);
}

#[test]
fn roll_info_round_trip() {
    let tmp = std::env::temp_dir().join(format!("nlp_roll_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    assert!(load_roll_info(&tmp).is_none());
    let mut info = RollInfo {
        name: "Roll 7".into(),
        ..Default::default()
    };
    info.metadata.film_stock = "Portra 400".into();
    save_roll_info(&tmp, &info).unwrap();
    assert_eq!(load_roll_info(&tmp), Some(info));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn old_sidecars_keep_settings_but_need_a_new_convert() {
    let old = r#"{"version": 1,
        "settings": {"contrast": 12, "tone_profile": "LogarithmicRich", "curve_points": "Auto"},
        "analysis": {"origins": []},
        "metadata": {"film_stock": "Portra 400"}}"#;
    let sc = parse(old).unwrap();
    assert_eq!(sc.settings.contrast, 12.0);
    assert_eq!(sc.metadata.film_stock, "Portra 400");
    assert!(sc.analysis.is_none() && sc.roll.is_none());
    let mut cur = sc.clone();
    cur.version = VERSION;
    let back = parse(&serde_json::to_string(&cur).unwrap()).unwrap();
    assert_eq!(back.settings, sc.settings);
}

#[test]
fn old_defaults_with_scan_panel_settings_load() {
    let json = r#"{"last_folder":"/x","scan":{"dpi":1800,"infrared":false}}"#;
    let d = super::defaults::parse_defaults(json).unwrap();
    assert_eq!(d.last_folder, Some(PathBuf::from("/x")));
}

#[test]
fn defaults_without_projects_load() {
    let d: Defaults = serde_json::from_str(r#"{"last_folder":"/x"}"#).unwrap();
    assert!(d.projects.is_empty());
    let mut d = d;
    remember_project(&mut d, Path::new("/a"));
    remember_project(&mut d, Path::new("/b"));
    remember_project(&mut d, Path::new("/a"));
    assert_eq!(d.projects, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
}

#[test]
fn queued_saves_land_in_order_after_flush() {
    let tmp = std::env::temp_dir().join(format!("nlp_queue_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let img = tmp.join("q.tif");
    let mut sc = Sidecar::default();
    for c in [1.0, 2.0, 3.0] {
        sc.settings.contrast = c;
        save_queued(&img, &sc).unwrap();
    }
    flush();
    assert!(take_save_errors().is_empty());
    assert_eq!(load(&img).unwrap().settings.contrast, 3.0);
    assert!(!sidecar_path(&img).with_extension("json.tmp").exists());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn queued_save_is_visible_to_load_before_flush() {
    let tmp = std::env::temp_dir().join(format!("nlp_queue_read_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let img = tmp.join("q.tif");
    let mut sc = Sidecar::default();
    sc.settings.contrast = 12.0;
    save_queued(&img, &sc).unwrap();
    assert_eq!(load(&img).unwrap().settings.contrast, 12.0);
    sc.settings.contrast = 34.0;
    save_queued(&img, &sc).unwrap();
    assert_eq!(load(&img).unwrap().settings.contrast, 34.0);
    flush();
    assert_eq!(load(&img).unwrap().settings.contrast, 34.0);
    assert!(take_save_errors().is_empty());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn sidecar_paths_use_nlp_subfolder() {
    let img = PathBuf::from("/photos/roll_1/frame_01.dng");
    assert_eq!(
        sidecar_path(&img),
        PathBuf::from("/photos/roll_1/NLP/frame_01.dng.nlp.json")
    );
    assert_eq!(
        legacy_sidecar_path(&img),
        PathBuf::from("/photos/roll_1/frame_01.dng.nlp.json")
    );

    let relative = PathBuf::from("frame_02.tif");
    assert_eq!(
        sidecar_path(&relative),
        PathBuf::from("NLP/frame_02.tif.nlp.json")
    );
}

#[test]
fn save_and_load_in_nlp_folder() {
    let tmp = std::env::temp_dir().join(format!("nlp_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let img = tmp.join("test.tif");
    std::fs::write(&img, b"fake_image_bytes").unwrap();

    let sc = Sidecar {
        version: 1,
        ..Default::default()
    };
    save(&img, &sc).expect("save sidecar");

    let expected_path = tmp.join("NLP").join("test.tif.nlp.json");
    assert!(expected_path.exists(), "Sidecar must be in NLP subfolder");

    let loaded = load(&img).expect("load sidecar");
    assert_eq!(loaded.version, VERSION);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn legacy_sidecar_migrates_to_nlp_folder() {
    let tmp = std::env::temp_dir().join(format!("nlp_migrate_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let img = tmp.join("test.tif");
    std::fs::write(&img, b"fake_image_bytes").unwrap();

    // Write legacy sidecar directly in the scan directory
    let legacy_path = tmp.join("test.tif.nlp.json");
    let sc = Sidecar {
        version: 1,
        ..Default::default()
    };
    std::fs::write(&legacy_path, serde_json::to_string(&sc).unwrap()).unwrap();
    assert!(legacy_path.exists());

    // Loading should find the legacy file and migrate it to NLP/
    let loaded = load(&img).expect("load migrated sidecar");
    assert_eq!(loaded.version, 1);

    let new_path = tmp.join("NLP").join("test.tif.nlp.json");
    assert!(
        new_path.exists(),
        "Migrated sidecar must now exist in NLP/ folder"
    );
    assert!(
        !legacy_path.exists(),
        "Legacy sidecar in root should be removed"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn lightweight_summary_matches_full_load() {
    use crate::engine::curve::ChannelLevels;
    use crate::engine::pipeline::{Analysis, AutoWb};
    use crate::engine::settings::Settings;

    let tmp = std::env::temp_dir().join(format!("nlp_summary_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let img = tmp.join("s.tif");

    let mut sc = Sidecar {
        flag: Flag::Pick,
        ..Default::default()
    };
    save(&img, &sc).unwrap();
    let summary = load_summary(&img).unwrap();
    assert_eq!(summary.flag, Flag::Pick);
    assert!(!summary.converted);

    sc.analysis = Some(Analysis {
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
    });
    sc.flag = Flag::Reject;
    save_queued(&img, &sc).unwrap();
    let queued = load_summary(&img).unwrap();
    assert_eq!((queued.flag, queued.converted), (Flag::Reject, true));
    flush();
    let summary = load_summary(&img).unwrap();
    assert_eq!((summary.flag, summary.converted), (Flag::Reject, true));
    let _ = std::fs::remove_dir_all(&tmp);
}

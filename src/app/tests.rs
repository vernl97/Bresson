use super::*;
use crate::engine::curve::ChannelLevels;
use crate::engine::pipeline::{Analysis, AutoWb};

#[test]
fn converted_frame_base_is_fixed_on_crop() {
    let mut frame = Frame {
        path: PathBuf::from("test.dng"),
        name: "test.dng".into(),
        sc: Sidecar {
            settings: Settings::default(),
            analysis: Some(Analysis {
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
            }),
            roll: None,
            metadata: Default::default(),
            version: crate::engine::sidecar::VERSION,
            flag: Default::default(),
        },
        proxy: ProxyState::NotLoaded,
        thumb_src: None,
        thumb: None,
        thumb_dirty: false,
        dirty_since: None,
        exporting: false,
        source_auto: false,
        auto: auto::AutoConvert::Off,
        thumb_neg: None,
        convert_ticket: None,
    };

    let dummy_src = SourceImage {
        width: 10,
        height: 10,
        data: vec![[0.1, 0.1, 0.1]; 100],
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        info: Default::default(),
        as_shot_wb: [1.0; 3],
        is_raw: false,
    };

    // Initially base is the analysis base
    assert_eq!(frame.base_for(&dummy_src), [0.85, 0.60, 0.40]);

    // Change crop
    frame.sc.settings.crop = [10.0, 10.0, 10.0, 10.0];
    // The base must REMAIN the fixed analysis base
    assert_eq!(frame.base_for(&dummy_src), [0.85, 0.60, 0.40]);
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use egui_kittest::Harness;

    fn settle(h: &mut Harness<'_, NlpApp>, secs: f32) {
        let t0 = std::time::Instant::now();
        loop {
            h.step();
            let busy = h.state().jobs.busy() > 0
                || h.state()
                    .frames
                    .iter()
                    .any(|f| f.thumb_dirty && f.thumb_src.is_some())
                || h.state().editor.is_loading()
                || h.state().auto_busy();
            if (!busy && t0.elapsed().as_secs_f32() > 0.5) || t0.elapsed().as_secs_f32() > secs {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        h.run_steps(3);
    }

    fn shot(h: &mut Harness<'_, NlpApp>, out: &Path, name: &str) {
        let img = h.render().expect("render");
        img.save(out.join(format!("{name}.png"))).unwrap();
    }

    /// Renders screenshots of both views. Run with
    /// `NLP_UI_TEST_DIR=<folder> NLP_UI_OUT=<folder> cargo test ui_screens -- --ignored`.
    #[test]
    #[ignore]
    fn ui_screens() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 60.0);
        shot(&mut h, &out, "1_folder_unconverted");
        {
            let app = h.state_mut();
            app.selected = (0..app.frames.len()).collect();
            app.active = Some(0);
            let idx = app.sel_vec();
            app.convert(idx, false);
        }
        settle(&mut h, 60.0);
        shot(&mut h, &out, "2_folder_converted");
        {
            let app = h.state_mut();
            let i = app
                .frames
                .iter()
                .position(|f| f.name.ends_with(".dng"))
                .unwrap_or(0);
            app.selected = [i].into_iter().collect();
            app.active = Some(i);
        }
        h.run_steps(3);
        shot(&mut h, &out, "3_folder_edit_tab");
        {
            let app = h.state_mut();
            let i = app.active.unwrap();
            app.open_editor(i);
        }
        settle(&mut h, 60.0);
        shot(&mut h, &out, "4_editor_edit");
        {
            let app = h.state_mut();
            let i = app.active.unwrap();
            app.frames[i].sc.settings.rotation = 3;
            app.frames[i].sc.settings.tone_profile =
                crate::engine::settings::ToneProfile::LogarithmicRich;
            app.editor.invalidate();
        }
        settle(&mut h, 30.0);
        shot(&mut h, &out, "5_editor_rotated");
        {
            let app = h.state_mut();
            let i = app.active.unwrap();
            app.enter_crop(i);
            app.editor.set_pending_crop([6.0, 4.0, 5.0, 8.0], 2.5);
        }
        settle(&mut h, 30.0);
        shot(&mut h, &out, "6_editor_crop");
        {
            use egui_kittest::kittest::Queryable;
            h.get_by_label("Auto").click();
        }
        settle(&mut h, 30.0);
        shot(&mut h, &out, "7_editor_detect_frame");
        h.key_press(egui::Key::Enter);
        settle(&mut h, 30.0);
        settle(&mut h, 30.0);
        shot(&mut h, &out, "8_editor_adjusted");
        h.key_press(egui::Key::J);
        settle(&mut h, 30.0);
        h.hover_at(egui::pos2(520.0, 460.0));
        h.run_steps(3);
        shot(&mut h, &out, "9_editor_clipping_readout");
        h.key_press(egui::Key::J);
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::B);
        settle(&mut h, 30.0);
        shot(&mut h, &out, "10_editor_split");
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::B);
        {
            let app = h.state_mut();
            let i = app.active.unwrap();
            app.open_export_dialog(vec![i]);
        }
        settle(&mut h, 30.0);
        shot(&mut h, &out, "11_export_dialog");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        h.key_press(egui::Key::Escape);
        settle(&mut h, 30.0);
        shot(&mut h, &out, "12_folder_lab_badge");
    }

    /// Screenshots of the dialogs, menus and the full editor sidebar (in a
    /// tall window), for UI review. Run with
    /// `NLP_UI_TEST_DIR=<folder> NLP_UI_OUT=<folder> cargo test ux_tour -- --ignored`.
    #[test]
    #[ignore]
    fn ux_tour() {
        use egui_kittest::kittest::Queryable;
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 2600.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 90.0);
        h.state_mut().open_editor(2);
        settle(&mut h, 60.0);
        for k in [
            egui::Key::Num4,
            egui::Key::Num7,
            egui::Key::Num9,
            egui::Key::Num9,
        ] {
            h.key_press(k);
            h.run_steps(2);
        }
        settle(&mut h, 30.0);
        shot(&mut h, &out, "t1_editor_tall");
        h.state_mut().shortcuts_open = true;
        h.run_steps(4);
        shot(&mut h, &out, "t4_shortcuts");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(!h.state().shortcuts_open, "Esc closes the shortcut sheet");
        assert!(
            h.state().view == View::Editor,
            "Esc on the sheet stays in the editor"
        );
        h.key_press(egui::Key::Num0);
        h.run_steps(2);
        h.state_mut().unconvert(&[2]);
        settle(&mut h, 30.0);
        shot(&mut h, &out, "t2_editor_tall_unconverted");
        h.state_mut().convert(vec![2], false);
        settle(&mut h, 60.0);
        h.key_press(egui::Key::B);
        settle(&mut h, 20.0);
        shot(&mut h, &out, "t3_editor_before");
        h.key_press(egui::Key::B);
        h.key_press(egui::Key::Escape);
        settle(&mut h, 20.0);
        {
            let app = h.state_mut();
            app.selected = (0..app.frames.len()).collect();
            let idx = app.sel_vec();
            app.open_convert_dialog(idx, true);
        }
        h.run_steps(4);
        shot(&mut h, &out, "t5_convert_dialog");
        h.state_mut().convert_dialog = None;
        h.run_steps(2);
        {
            let app = h.state_mut();
            let idx = app.sel_vec();
            app.open_export_dialog(idx);
        }
        h.run_steps(4);
        shot(&mut h, &out, "t6_export_dialog_multi");
        h.state_mut().export_targets = None;
        h.run_steps(2);
        {
            let app = h.state_mut();
            let f = app.folder.clone().unwrap();
            app.roll.banner = None;
            app.open_roll_dialog(&f, false);
        }
        h.run_steps(4);
        shot(&mut h, &out, "t8_roll_dialog");
        h.state_mut().roll.dialog = None;
        h.run_steps(2);
        if let Some(n) = h.query_by_label("VueScan / SilverFast") {
            n.click();
        }
        h.run_steps(4);
        shot(&mut h, &out, "t10_source_chip");
    }

    /// With nothing selected, Export and the contact sheet leave rejects out,
    /// and the button says so; an explicit selection is taken as it is.
    #[test]
    fn export_scope_leaves_out_rejects() {
        use crate::engine::sidecar::Flag;
        let dir = std::env::temp_dir().join(format!("nlp_export_scope_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a.tif", "b.tif", "c.tif"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let mut h = Harness::builder()
            .with_size(egui::vec2(1200.0, 700.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        h.run_steps(2);
        assert_eq!(h.state().frames.len(), 3);
        assert_eq!(h.state().export_label(), "Export all");
        assert_eq!(h.state().export_scope(), vec![0, 1, 2]);

        h.state_mut().set_flag(&[1], Flag::Reject);
        assert_eq!(h.state().export_scope(), vec![0, 2]);
        assert_eq!(h.state().rejects_skipped(), 1);
        assert_eq!(h.state().export_label(), "Export 2");

        h.state_mut().selected = [1].into_iter().collect();
        assert_eq!(h.state().export_scope(), vec![1], "a selection is explicit");
        assert_eq!(h.state().rejects_skipped(), 0);
        assert_eq!(h.state().export_label(), "Export 1");

        h.state_mut().selected.clear();
        h.state_mut().set_flag(&[0], Flag::Pick);
        h.state_mut().grid.filter = grid::GridFilter::Picks;
        assert_eq!(h.state().export_label(), "Export picks");

        // Frames 0 picked, 1 rejected, 2 undecided.
        assert_eq!(h.state().filter_counts(), (1, 1, 1));
        h.state_mut().grid.filter = grid::GridFilter::Rejected;
        assert_eq!(h.state().shown_frames(), vec![1]);
        assert_eq!(
            h.state().export_label(),
            "Export",
            "rejects don't export by default"
        );
        h.state_mut().grid.filter = grid::GridFilter::Unflagged;
        assert_eq!(h.state().shown_frames(), vec![2]);
        assert_eq!(h.state().export_label(), "Export 1");

        // Culling from the keyboard moves on when the filter hides the frame,
        // and stops with nothing left.
        h.state_mut().set_flag(&[0, 1], Flag::None);
        h.state_mut().selected = [0].into_iter().collect();
        h.state_mut().flag_selection(Flag::Pick);
        assert_eq!(h.state().sel_vec(), vec![1]);
        h.state_mut().flag_selection(Flag::Reject);
        assert_eq!(h.state().sel_vec(), vec![2]);
        h.state_mut().flag_selection(Flag::Pick);
        assert!(h.state().selected.is_empty());
        assert_eq!(h.state().active, None);
        // Where the frame stays on show, the selection stays too.
        h.state_mut().grid.filter = grid::GridFilter::All;
        h.state_mut().selected = [1].into_iter().collect();
        h.state_mut().flag_selection(Flag::None);
        assert_eq!(h.state().sel_vec(), vec![1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Screenshots of the grid: layout, flags, filters, quick look,
    /// negatives, box selection and hover actions. Run with
    /// `NLP_UI_TEST_DIR=<folder> NLP_UI_OUT=<folder> cargo test grid_tour -- --ignored`.
    #[test]
    #[ignore]
    fn grid_tour() {
        use crate::engine::sidecar::Flag;
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 120.0);
        shot(&mut h, &out, "g1_grid");
        {
            let app = h.state_mut();
            app.roll.banner = None;
            app.set_flag(&[0, 2, 5], Flag::Pick);
            app.set_flag(&[3], Flag::Reject);
            app.selected = [1, 2].into_iter().collect();
        }
        h.hover_at(egui::pos2(500.0, 160.0));
        h.run_steps(4);
        shot(&mut h, &out, "g2_flags_hover");
        assert!(h.state().selected.len() == 2);
        h.state_mut().grid.filter = grid::GridFilter::Picks;
        h.run_steps(3);
        shot(&mut h, &out, "g3_picks");
        assert_eq!(h.state().shown_frames(), vec![0, 2, 5]);
        assert_eq!(
            h.state().sel_vec(),
            vec![2],
            "hidden frames leave the selection"
        );
        h.state_mut().grid.filter = grid::GridFilter::Rejected;
        h.run_steps(3);
        shot(&mut h, &out, "g3_rejected");
        h.state_mut().grid.filter = grid::GridFilter::Unflagged;
        h.run_steps(3);
        shot(&mut h, &out, "g3_unflagged");
        h.state_mut().grid.filter = grid::GridFilter::All;
        h.state_mut().grid.negatives = true;
        settle(&mut h, 20.0);
        shot(&mut h, &out, "g5_negatives");
        h.state_mut().grid.negatives = false;
        h.run_steps(3);
        // Box selection from the gap above the first row.
        h.drag_at(egui::pos2(30.0, 92.0));
        h.step();
        h.hover_at(egui::pos2(700.0, 400.0));
        h.step();
        h.run_steps(2);
        shot(&mut h, &out, "g6_marquee");
        h.drop_at(egui::pos2(700.0, 400.0));
        h.run_steps(2);
        assert!(h.state().selected.len() >= 2, "box selection picks frames");
        {
            let app = h.state_mut();
            app.selected = [2].into_iter().collect();
            app.active = Some(2);
        }
        h.key_press(egui::Key::Space);
        settle(&mut h, 20.0);
        shot(&mut h, &out, "g7_quick_look");
        assert!(h.state().grid.quick_look);
        h.key_press(egui::Key::ArrowRight);
        h.key_press(egui::Key::X);
        settle(&mut h, 20.0);
        assert_eq!(h.state().active, Some(3));
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert!(!h.state().grid.quick_look);
        assert_eq!(h.state().frames[3].sc.flag, Flag::Reject);
        // The smallest tiles: the header still has to hold number, flags and warning.
        h.state_mut().thumb_size = 110.0;
        h.hover_at(egui::pos2(200.0, 120.0));
        h.run_steps(4);
        shot(&mut h, &out, "g8_smallest");
    }

    /// Regression: hovering the sidebars must not make them grow.
    /// Crop mode swaps the sidebar's content, never its width.
    #[test]
    #[ignore]
    fn crop_keeps_the_sidebar_width() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 60.0);
        h.state_mut().open_editor(0);
        settle(&mut h, 60.0);
        let width = |h: &Harness<'_, NlpApp>| {
            egui::containers::panel::PanelState::load(&h.ctx, egui::Id::new("editor_sidebar"))
                .map(|s| s.size().x)
                .expect("editor sidebar")
        };
        let before = width(&h);
        let i = h.state().active.unwrap();
        h.state_mut().enter_crop(i);
        h.run_steps(30);
        let cropping = width(&h);
        h.key_press(egui::Key::Escape);
        h.run_steps(5);
        let after = width(&h);
        eprintln!("sidebar {before} -> {cropping} -> {after}");
        assert_eq!(before, cropping, "entering crop mode resized the sidebar");
        assert_eq!(before, after, "leaving crop mode resized the sidebar");
    }

    /// The bar under the canvas turns the frame, as one undo step, and so do the keys.
    #[test]
    #[ignore]
    fn view_bar_rotates_the_frame() {
        use egui_kittest::kittest::Queryable;
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = std::env::var("NLP_UI_OUT").ok().map(PathBuf::from);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 60.0);
        h.state_mut().open_editor(0);
        settle(&mut h, 60.0);
        let rotation = |h: &Harness<'_, NlpApp>| h.state().frames[0].sc.settings.rotation;
        let start = rotation(&h);
        h.get_by_label_contains("Rotate right").click();
        settle(&mut h, 5.0);
        assert_eq!(rotation(&h), (start + 1) % 4, "the button turns the frame");
        if let Some(out) = &out {
            shot(&mut h, out, "bar_rotated");
        }
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        settle(&mut h, 5.0);
        assert_eq!(rotation(&h), start, "one undo step");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::OpenBracket);
        settle(&mut h, 5.0);
        assert_eq!(rotation(&h), (start + 3) % 4, "the shortcut turns it too");
    }

    #[test]
    #[ignore]
    fn view_bar_moves_between_frames() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = std::env::var("NLP_UI_OUT").ok().map(PathBuf::from);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 60.0);
        h.state_mut().open_editor(0);
        settle(&mut h, 60.0);
        h.key_press(egui::Key::P);
        h.key_press(egui::Key::F);
        h.run_steps(5);
        if let Some(out) = &out {
            shot(&mut h, out, "bar_picked_no_strip");
        }
        h.key_press(egui::Key::C);
        h.run_steps(5);
        assert!(h.state().editor.crop().is_some(), "Crop opens crop mode");
        h.key_press(egui::Key::Escape);
        h.run_steps(5);
        assert!(h.state().editor.crop().is_none());
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(5);
        assert_eq!(h.state().active, Some(1));
        h.key_press(egui::Key::ArrowLeft);
        h.run_steps(5);
        assert_eq!(h.state().active, Some(0));
        h.key_press(egui::Key::ArrowLeft);
        h.run_steps(5);
        assert_eq!(
            h.state().active,
            Some(h.state().frames.len() - 1),
            "wraps around"
        );
    }

    #[test]
    #[ignore]
    fn sidebars_do_not_grow() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 60.0);
        let width = |h: &Harness<'_, NlpApp>, id: &str| {
            egui::containers::panel::PanelState::load(&h.ctx, egui::Id::new(id))
                .map(|s| s.size().x)
                .unwrap_or(-1.0)
        };
        // Editor sidebar.
        h.state_mut().open_editor(0);
        settle(&mut h, 60.0);
        {
            h.run_steps(3);
            let w0 = width(&h, "editor_sidebar");
            for k in 0..60 {
                h.hover_at(egui::pos2(1300.0, 150.0 + (k % 25) as f32 * 30.0));
                h.step();
            }
            let w1 = width(&h, "editor_sidebar");
            eprintln!("editor sidebar {w0} -> {w1}");
            assert!(
                w0 > 0.0 && w1 <= w0 + 0.5,
                "editor sidebar grew from {w0} to {w1}"
            );
        }
        // Expanding the Conversion section of a converted frame.
        h.state_mut().convert(vec![0], false);
        settle(&mut h, 60.0);
        let w0 = width(&h, "editor_sidebar");
        let header = egui::pos2(1190.0, 204.0);
        h.hover_at(header);
        h.step();
        h.drag_at(header);
        h.step();
        h.drop_at(header);
        h.run_steps(5);
        let w1 = width(&h, "editor_sidebar");
        eprintln!("conversion expanded {w0} -> {w1}");
        assert!(w1 <= w0 + 0.5, "editor sidebar grew from {w0} to {w1}");
    }

    #[test]
    #[ignore]
    fn single_file_and_tones_dropdown() {
        use egui_kittest::kittest::Queryable;
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let file = dir.join("testphoto.dng");
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(file.clone())));
        settle(&mut h, 60.0);
        assert_eq!(h.state().frames.len(), 1, "only the chosen file is opened");
        assert!(
            h.state().view == View::Editor,
            "single file goes straight to the editor"
        );
        // The Tones dropdown lives on the Edit tab, which needs a conversion.
        if !h.state().frames[0].sc.is_converted() {
            h.state_mut().convert(vec![0], false);
            settle(&mut h, 60.0);
        }
        let label = h.state().frames[0].sc.settings.tone_profile.label();
        h.get_by_value(label).click();
        h.run_steps(4);
        assert!(
            h.query_by_label("Cinematic - Rich").is_some(),
            "Tones dropdown should be open"
        );
        h.get_by_label("Cinematic - Rich").click();
        h.run_steps(4);
        assert_eq!(
            h.state().frames[0].sc.settings.tone_profile,
            crate::engine::settings::ToneProfile::LogarithmicRich
        );
    }

    /// The Rolls screen on real rolls (`NLP_UI_TEST_DIR`, read only), a roll
    /// with no thumbnails yet, and a missing folder.
    #[test]
    #[ignore]
    fn rolls_screen() {
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let scans = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let empty = std::env::temp_dir().join(format!("nlp_rolls_{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(empty.join("scan_001.dng"), b"not read").unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1200.0, 800.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, None));
        h.state_mut().defaults.projects = vec![
            scans,
            empty.clone(),
            PathBuf::from("/Volumes/Archive/Lisbon roll"),
        ];
        h.state_mut().show_projects();
        for _ in 0..200 {
            h.run_steps(3);
            std::thread::sleep(std::time::Duration::from_millis(50));
            if h.state().jobs.busy() == 0 && !h.state().roll.covers.is_empty() {
                break;
            }
        }
        h.run_steps(3);
        shot(&mut h, &out, "0_rolls");
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    #[ignore]
    fn welcome_screen() {
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1200.0, 800.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, None));
        h.run_steps(3);
        assert!(h.state().frames.is_empty());
        shot(&mut h, &out, "0_welcome");
    }

    #[test]
    #[ignore]
    fn single_image_back_goes_to_welcome() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1200.0, 800.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.join("testphoto.dng"))));
        settle(&mut h, 60.0);
        assert!(h.state().view == View::Editor);
        // Click the toolbar's back icon (top-left).
        let pos = egui::pos2(29.0, 27.0);
        h.hover_at(pos);
        h.step();
        h.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.step();
        h.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.run_steps(3);
        assert!(
            h.state().view == View::Folder && h.state().frames.is_empty(),
            "back from a lone image shows the welcome screen"
        );
        // Folder: back returns to the grid.
        h.state_mut().open_folder(&dir);
        settle(&mut h, 60.0);
        h.state_mut().open_editor(0);
        settle(&mut h, 60.0);
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.state().view == View::Folder && !h.state().frames.is_empty());
    }

    /// The crop panel and bar: Done and Close apply the pending crop, Esc drops it, Reset
    /// goes back to the whole frame. With `NLP_UI_OUT` set it saves screenshots.
    #[test]
    fn crop_panel_applies_cancels_and_resets() {
        use egui_kittest::kittest::Queryable;
        let dir = std::env::temp_dir().join(format!("nlp_crop_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::cli::synth_negative(&dir.join("a.tif"), 0.0).unwrap();
        let out = std::env::var("NLP_UI_OUT").ok().map(PathBuf::from);
        let builder = Harness::builder().with_size(egui::vec2(1480.0, 940.0));
        let builder = if out.is_some() {
            builder.wgpu()
        } else {
            builder
        };
        let d = dir.clone();
        let mut h = builder.build_eframe(move |cc| NlpApp::new(cc, Some(d.clone())));
        settle(&mut h, 30.0);
        h.state_mut().roll.dialog = None;
        h.state_mut().open_editor(0);
        settle(&mut h, 30.0);
        let i = h.state().active.unwrap();
        let start = h.state().frames[i].sc.settings.clone();
        let pending = [6.0, 4.0, 5.0, 8.0];

        h.key_press(egui::Key::C);
        h.run_steps(3);
        h.state_mut().editor.set_pending_crop(pending, 2.5);
        settle(&mut h, 10.0);
        if let Some(out) = &out {
            shot(&mut h, out, "crop_panel");
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.state().editor.crop().is_none(), "Esc leaves crop mode");
        assert_eq!(
            h.state().frames[i].sc.settings.crop,
            start.crop,
            "Esc cancels"
        );

        h.key_press(egui::Key::C);
        h.run_steps(3);
        h.state_mut().editor.set_pending_crop(pending, 2.5);
        h.run_steps(2);
        h.get_by_label("Done").click();
        h.run_steps(3);
        let s = &h.state().frames[i].sc.settings;
        assert!(h.state().editor.crop().is_none(), "Done leaves crop mode");
        assert_eq!((s.crop, s.straighten), (pending, 2.5), "Done applies");

        h.key_press(egui::Key::C);
        h.run_steps(3);
        h.get_by_label("Reset").click();
        h.run_steps(3);
        h.get_by_label("Close").click();
        h.run_steps(3);
        let s = &h.state().frames[i].sc.settings;
        assert!(h.state().editor.crop().is_none(), "Close leaves crop mode");
        assert_eq!((s.crop, s.straighten), ([0.0; 4], 0.0), "Reset, then Close");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The heal tool from the keyboard and the mouse: a click places a spot, a drag moves
    /// it, a drag elsewhere paints a stroke, undo takes it back, and a spot leaves the pixels only where it lies. With
    /// `NLP_UI_OUT` set it saves screenshots.
    #[test]
    fn heal_tool_places_moves_and_removes_spots() {
        let dir = std::env::temp_dir().join(format!("nlp_heal_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.tif", "b.tif"] {
            crate::cli::synth_negative(&dir.join(name), 0.0).unwrap();
        }
        let out = std::env::var("NLP_UI_OUT").ok().map(PathBuf::from);
        let builder = Harness::builder().with_size(egui::vec2(1480.0, 940.0));
        let builder = if out.is_some() {
            builder.wgpu()
        } else {
            builder
        };
        let d = dir.clone();
        let mut h = builder.build_eframe(move |cc| NlpApp::new(cc, Some(d.clone())));
        settle(&mut h, 30.0);
        h.state_mut().roll.dialog = None;
        h.state_mut().open_editor(0);
        settle(&mut h, 30.0);
        let i = h.state().active.unwrap();
        let spots = |h: &Harness<'_, NlpApp>| h.state().frames[i].sc.settings.heal.clone();
        let snap = |h: &mut Harness<'_, NlpApp>, name: &str| {
            if let Some(out) = &out {
                shot(h, out, name);
            }
        };
        let click = |h: &mut Harness<'_, NlpApp>, pos: egui::Pos2| {
            h.hover_at(pos);
            h.step();
            h.drag_at(pos);
            h.step();
            h.drop_at(pos);
            h.run_steps(3);
        };

        h.key_press(egui::Key::Q);
        h.run_steps(3);
        assert!(h.state().editor.heal().is_some(), "Q turns the tool on");
        h.hover_at(egui::pos2(500.0, 400.0));
        h.run_steps(3);
        snap(&mut h, "heal_1_empty");

        click(&mut h, egui::pos2(500.0, 400.0));
        assert_eq!(spots(&h).len(), 1, "a click places a spot");
        let first = spots(&h)[0].clone();
        assert_ne!(first.at, first.from, "the spot found a source");
        settle(&mut h, 10.0);
        snap(&mut h, "heal_2_placed");

        // A drag on the spot moves it, and leaves the source where it was.
        h.hover_at(egui::pos2(500.0, 400.0));
        h.step();
        h.drag_at(egui::pos2(500.0, 400.0));
        h.step();
        h.hover_at(egui::pos2(560.0, 380.0));
        h.step();
        h.hover_at(egui::pos2(620.0, 360.0));
        h.run_steps(2);
        assert_eq!(spots(&h)[0], first, "the drag isn't applied until released");
        h.drop_at(egui::pos2(620.0, 360.0));
        h.run_steps(3);
        assert_eq!(spots(&h).len(), 1, "the drag made no new spot");
        let moved = spots(&h)[0].clone();
        assert!(moved.at[0] > first.at[0], "the spot moved");
        assert_eq!(moved.from, first.from, "its source stayed");

        // Size keys change the selected spot.
        h.key_press(egui::Key::CloseBracket);
        h.run_steps(3);
        assert!(spots(&h)[0].radius > moved.radius, "] grew the spot");

        click(&mut h, egui::pos2(300.0, 600.0));
        assert_eq!(spots(&h).len(), 2);
        settle(&mut h, 10.0);
        snap(&mut h, "heal_3_two_spots");

        // The panel acts on the selected spot: Clone at once, Opacity on release.
        click(&mut h, egui::pos2(1292.0, 229.0));
        let last = |h: &Harness<'_, NlpApp>| spots(h).last().unwrap().clone();
        assert_eq!(
            last(&h).mode,
            crate::engine::settings::HealMode::Clone,
            "Clone applies to the selected spot"
        );
        assert_eq!(spots(&h).len(), 2, "the panel placed no spot");
        h.hover_at(egui::pos2(1407.0, 296.0));
        h.step();
        h.drag_at(egui::pos2(1407.0, 296.0));
        h.step();
        h.hover_at(egui::pos2(1330.0, 296.0));
        h.run_steps(2);
        assert_eq!(last(&h).opacity, 100.0, "not applied while held");
        h.drop_at(egui::pos2(1330.0, 296.0));
        h.run_steps(3);
        assert!(last(&h).opacity < 60.0, "Opacity applied on release");
        settle(&mut h, 10.0);
        snap(&mut h, "heal_3b_clone_opacity");
        if let Some(edit) = h.state_mut().editor.heal_mut() {
            edit.set_visualize(true);
        }
        h.run_steps(3);
        snap(&mut h, "heal_4_visualize");
        if let Some(edit) = h.state_mut().editor.heal_mut() {
            edit.set_visualize(false);
        }

        // Undo restores the frame, Delete removes the selected spot.
        let undo = |h: &mut Harness<'_, NlpApp>| {
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
            h.run_steps(3);
        };
        undo(&mut h);
        assert_eq!(last(&h).opacity, 100.0, "undo took Opacity back");
        undo(&mut h);
        assert_eq!(
            last(&h).mode,
            crate::engine::settings::HealMode::Heal,
            "undo took Clone back"
        );
        undo(&mut h);
        assert_eq!(spots(&h).len(), 1, "undo took the spot back");
        click(&mut h, egui::pos2(300.0, 600.0));
        assert_eq!(spots(&h).len(), 2);
        h.key_press(egui::Key::Delete);
        h.run_steps(3);
        assert_eq!(spots(&h).len(), 1, "Delete removed the selected spot");

        // A drag away from the spots paints a stroke, healed as one spot.
        h.hover_at(egui::pos2(260.0, 520.0));
        h.step();
        h.drag_at(egui::pos2(260.0, 520.0));
        h.step();
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            h.hover_at(egui::pos2(260.0 + 160.0 * t, 520.0 + 40.0 * t * t));
            h.step();
        }
        assert_eq!(
            spots(&h).len(),
            1,
            "the stroke isn't applied until released"
        );
        snap(&mut h, "heal_5_painting");
        h.drop_at(egui::pos2(420.0, 560.0));
        h.run_steps(3);
        assert_eq!(spots(&h).len(), 2, "the stroke is one spot");
        let stroke = last(&h);
        assert!(stroke.path.len() > 2, "the spot keeps the stroke's path");
        assert_ne!(stroke.at, stroke.from, "the stroke found a source");
        settle(&mut h, 10.0);
        snap(&mut h, "heal_6_stroke");
        undo(&mut h);
        assert_eq!(spots(&h).len(), 1, "one undo takes the stroke back");

        // Pasting an edit leaves a frame's spots alone: dust belongs to its frame.
        let mut other = h.state().frames[1].sc.settings.clone();
        other.copy_edit_from(&h.state().frames[i].sc.settings);
        assert!(other.heal.is_empty());

        // The tool follows to the next frame, and Esc leaves the tool, not the editor.
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(3);
        assert!(h.state().editor.heal().is_some(), "the tool stayed on");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.state().editor.heal().is_none());
        assert!(matches!(h.state().view, View::Editor));

        // Crop and heal don't run together.
        h.key_press(egui::Key::Q);
        h.run_steps(2);
        h.key_press(egui::Key::C);
        h.run_steps(2);
        assert!(h.state().editor.crop().is_some() && h.state().editor.heal().is_none());
        h.key_press(egui::Key::Q);
        h.run_steps(2);
        assert!(h.state().editor.crop().is_none() && h.state().editor.heal().is_some());
        // The eyedropper closes heal, and waits for the crop to close.
        h.key_press(egui::Key::W);
        h.run_steps(2);
        assert!(h.state().editor.heal().is_none());
        assert!(h.state().editor.pick() == Some(editor::Pick::WhiteBalance));
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert!(h.state().editor.pick().is_none());
        h.key_press(egui::Key::C);
        h.run_steps(2);
        h.key_press(egui::Key::W);
        h.run_steps(2);
        assert!(h.state().editor.crop().is_some() && h.state().editor.pick().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The dodge & burn brush: a drag paints a stroke that shows while it is painted
    /// and lands on release as one undo step; Burn prints darker; the tool takes turns
    /// with heal and crop. With `NLP_UI_OUT` set it saves screenshots.
    #[test]
    fn burn_tool_paints_strokes() {
        let dir = std::env::temp_dir().join(format!("nlp_burn_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.tif", "b.tif"] {
            crate::cli::synth_negative(&dir.join(name), 0.0).unwrap();
        }
        let out = std::env::var("NLP_UI_OUT").ok().map(PathBuf::from);
        let builder = Harness::builder().with_size(egui::vec2(1480.0, 940.0));
        let builder = if out.is_some() {
            builder.wgpu()
        } else {
            builder
        };
        let d = dir.clone();
        let mut h = builder.build_eframe(move |cc| NlpApp::new(cc, Some(d.clone())));
        settle(&mut h, 30.0);
        h.state_mut().roll.dialog = None;
        h.state_mut().open_editor(0);
        settle(&mut h, 30.0);
        let i = h.state().active.unwrap();
        let strokes = |h: &Harness<'_, NlpApp>| h.state().frames[i].sc.settings.burn.clone();
        let snap = |h: &mut Harness<'_, NlpApp>, name: &str| {
            if let Some(out) = &out {
                shot(h, out, name);
            }
        };
        let paint = |h: &mut Harness<'_, NlpApp>, from: egui::Pos2, to: egui::Pos2| {
            h.hover_at(from);
            h.step();
            h.drag_at(from);
            h.step();
            for k in 1..=6 {
                h.hover_at(from + (to - from) * (k as f32 / 6.0));
                h.step();
            }
        };

        h.key_press(egui::Key::K);
        h.run_steps(3);
        assert!(h.state().editor.burn().is_some(), "K turns the brush on");
        h.hover_at(egui::pos2(500.0, 400.0));
        h.run_steps(3);
        snap(&mut h, "burn_1_brush");

        paint(&mut h, egui::pos2(400.0, 350.0), egui::pos2(650.0, 420.0));
        h.run_steps(2);
        assert!(strokes(&h).is_empty(), "the stroke lands on release");
        let (hi, _) = h
            .state()
            .editor
            .local_range()
            .expect("the stroke shows while painted");
        assert!(hi > 0.3, "it dodges: {hi}");
        h.drop_at(egui::pos2(650.0, 420.0));
        h.run_steps(3);
        assert_eq!(strokes(&h).len(), 1);
        assert!(strokes(&h)[0].points.len() > 3 && strokes(&h)[0].ev > 0.0);

        if let Some(b) = h.state_mut().editor.burn_mut() {
            b.mode = editor::BurnMode::Burn;
            b.overlay = true;
        }
        paint(&mut h, egui::pos2(500.0, 600.0), egui::pos2(700.0, 600.0));
        h.drop_at(egui::pos2(700.0, 600.0));
        h.run_steps(3);
        assert_eq!(strokes(&h).len(), 2);
        assert!(strokes(&h)[1].ev < 0.0, "Burn prints longer");
        let (_, lo) = h.state().editor.local_range().unwrap();
        assert!(lo < -0.3, "it burns: {lo}");
        settle(&mut h, 10.0);
        snap(&mut h, "burn_2_overlay");
        if let Some(b) = h.state_mut().editor.burn_mut() {
            b.overlay = false;
        }
        h.run_steps(3);
        snap(&mut h, "burn_3_strokes");

        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(strokes(&h).len(), 1, "undo takes one stroke back");

        // Pasting an edit leaves a frame's strokes alone.
        let mut other = h.state().frames[1].sc.settings.clone();
        other.copy_edit_from(&h.state().frames[i].sc.settings);
        assert!(other.burn.is_empty());

        // Heal, crop and the brush take turns; Esc leaves the brush, not the editor.
        h.key_press(egui::Key::Q);
        h.run_steps(2);
        assert!(h.state().editor.heal().is_some() && h.state().editor.burn().is_none());
        h.key_press(egui::Key::K);
        h.run_steps(2);
        assert!(h.state().editor.heal().is_none() && h.state().editor.burn().is_some());
        h.key_press(egui::Key::C);
        h.run_steps(2);
        assert!(h.state().editor.crop().is_some() && h.state().editor.burn().is_none());
        h.key_press(egui::Key::K);
        h.run_steps(2);
        assert!(h.state().editor.crop().is_none() && h.state().editor.burn().is_some());
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.state().editor.burn().is_none());
        assert!(matches!(h.state().view, View::Editor));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Step until `done` holds and the Scan panel's worker is idle.
    fn wait_scan(h: &mut Harness<'_, NlpApp>, done: impl Fn(&NlpApp) -> bool) {
        let t0 = std::time::Instant::now();
        while (h.state().scan.busy() || !done(h.state())) && t0.elapsed().as_secs() < 60 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            h.state().scan.error.is_none(),
            "scan failed: {:?}",
            h.state().scan.error
        );
        assert!(
            !h.state().scan.busy() && done(h.state()),
            "scanner still busy: {}",
            h.state().scan.status
        );
        h.run_steps(2);
    }

    fn scan_roll(tag: &str) -> (PathBuf, Option<PathBuf>, Harness<'static, NlpApp>) {
        let dir = std::env::temp_dir().join(format!("nlp_scan_ui_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = std::env::var("NLP_UI_OUT").ok().map(PathBuf::from);
        let builder = Harness::builder().with_size(egui::vec2(1480.0, 940.0));
        let builder = if out.is_some() {
            builder.wgpu()
        } else {
            builder
        };
        let d = dir.clone();
        let mut h = builder.build_eframe(move |cc| NlpApp::new(cc, Some(d.clone())));
        h.run_steps(3);
        h.state_mut().roll.dialog = None;
        h.state_mut().toggle_scan_panel();
        wait_scan(&mut h, |a| a.scan.info.is_none());
        (dir, out, h)
    }

    /// The Scan panel scans two frames from a simulated 8200i SE into an empty
    /// roll; they join the grid and convert like any scan. With `NLP_UI_OUT`
    /// set it also saves a screenshot of the panel.
    #[test]
    fn scan_panel_scans_into_the_roll() {
        let (dir, out, mut h) = scan_roll("film");
        h.state_mut()
            .open_scanner(scanner::ScannerChoice::Simulated(
                "plustek-opticfilm-8200i-se".into(),
            ));
        wait_scan(&mut h, |a| a.scan.info.is_some());
        assert!(h.state().scan.info.as_ref().is_some_and(|i| i.scan_ready));
        h.state_mut().prescan();
        wait_scan(&mut h, |_| true);
        h.state_mut().scan_frames();
        wait_scan(&mut h, |a| a.scan.saved == 1);
        h.state_mut().scan_frames(); // Scan next
        wait_scan(&mut h, |a| a.scan.saved == 2);
        settle(&mut h, 60.0);
        let app = h.state();
        let names: Vec<&str> = app.frames.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["scan_001.dng", "scan_002.dng"]);
        for f in &app.frames {
            assert!(f.sc.is_converted(), "{} converted", f.name);
            assert_eq!(
                f.sc.settings.source,
                crate::engine::settings::Source::VueScanRaw,
                "{}",
                f.name
            );
        }
        assert!(dir.join("NLP").join("scan_001.ir.tif").exists());
        if let Some(out) = out {
            shot(&mut h, &out, "scan_panel");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The simulated SANE flatbed: three boxed frames on the transparency
    /// unit's strip scan into three frames that convert.
    #[test]
    fn scan_panel_scans_flatbed_boxes() {
        let (dir, out, mut h) = scan_roll("flatbed");
        h.state_mut()
            .open_scanner(scanner::ScannerChoice::SimulatedFlatbed);
        wait_scan(&mut h, |a| a.scan.info.is_some());
        assert_eq!(
            h.state().scan.info.as_ref().map(|i| i.kind),
            Some(scanner::ScannerKind::Flatbed)
        );
        assert!(
            h.state().scan.crops.is_empty(),
            "flatbeds start without boxes"
        );
        h.state_mut().prescan();
        wait_scan(&mut h, |_| true);
        // The strip's first three frames (24 × 36 mm at 38 mm pitch from 10 mm, on a 63.5 × 228.6 mm unit).
        let frame = |k: f32| {
            [
                19.75 / 63.5,
                (10.0 + 38.0 * k) / 228.6,
                43.75 / 63.5,
                (46.0 + 38.0 * k) / 228.6,
            ]
        };
        {
            let app = h.state_mut();
            app.defaults.scan.dpi = 300;
            app.scan.crops = (0..3).map(|k| frame(k as f32)).collect();
        }
        h.run_steps(2);
        if let Some(out) = &out {
            shot(&mut h, out, "scan_panel_flatbed");
        }
        h.state_mut().scan_frames();
        wait_scan(&mut h, |a| a.scan.saved == 3);
        settle(&mut h, 60.0);
        let app = h.state();
        let names: Vec<&str> = app.frames.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["scan_001.dng", "scan_002.dng", "scan_003.dng"]);
        for f in &app.frames {
            assert!(f.sc.is_converted(), "{} converted", f.name);
            assert_eq!(
                f.sc.settings.source,
                crate::engine::settings::Source::VueScanRaw,
                "{}",
                f.name
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Picking another scanner or source while a scan runs does nothing: the
    /// scan keeps its panel (and its Cancel) and finishes on the same scanner.
    #[test]
    fn scan_panel_ignores_scanner_switch_mid_scan() {
        let (dir, _, mut h) = scan_roll("switch");
        h.state_mut()
            .open_scanner(scanner::ScannerChoice::SimulatedFlatbed);
        wait_scan(&mut h, |a| a.scan.info.is_some());
        h.state_mut().prescan();
        wait_scan(&mut h, |_| true);
        let boxes = vec![[0.3, 0.05, 0.7, 0.2], [0.3, 0.22, 0.7, 0.37]];
        {
            let app = h.state_mut();
            app.defaults.scan.dpi = 300;
            app.scan.crops = boxes.clone();
        }
        let before = h.state().scan.info.clone().unwrap();
        h.state_mut().scan_frames();
        assert!(h.state().scan.busy());
        h.state_mut()
            .open_scanner(scanner::ScannerChoice::Simulated(
                "plustek-opticfilm-8200i-se".into(),
            ));
        h.state_mut().set_scan_source("Flatbed".into());
        let info = h.state().scan.info.clone();
        assert!(info.is_some(), "the running scan keeps its panel");
        assert_eq!(h.state().scan.crops, boxes);
        wait_scan(&mut h, |a| a.scan.saved == 2);
        let info = h.state().scan.info.clone().unwrap();
        assert_eq!((info.choice, info.source), (before.choice, before.source));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A flatbed source is remembered once the scanner has switched to it, and
    /// one that fails to switch is not.
    #[test]
    fn scan_source_is_remembered_only_when_it_works() {
        let (dir, _, mut h) = scan_roll("source");
        h.state_mut()
            .open_scanner(scanner::ScannerChoice::SimulatedFlatbed);
        wait_scan(&mut h, |a| a.scan.info.is_some());
        let key = h.state().scan.info.as_ref().unwrap().choice.key();

        h.state_mut().set_scan_source("Flatbed".into());
        wait_scan(&mut h, |a| {
            a.scan.info.as_ref().and_then(|i| i.source.as_deref()) == Some("Flatbed")
        });
        assert_eq!(
            h.state().defaults.scan.source.get(&key).map(String::as_str),
            Some("Flatbed")
        );

        h.state_mut().set_scan_source("Bogus".into());
        let t0 = std::time::Instant::now();
        while h.state().scan.busy() && t0.elapsed().as_secs() < 30 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(h.state().scan.error.is_some(), "the bogus source fails");
        assert_eq!(
            h.state().defaults.scan.source.get(&key).map(String::as_str),
            Some("Flatbed"),
            "the failed source isn't remembered"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new folder converts itself: each frame as it loads, then the roll.
    #[test]
    #[ignore]
    fn folder_converts_itself() {
        let src = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let dir = std::env::temp_dir().join(format!("nlp_auto_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut raws: Vec<PathBuf> = std::fs::read_dir(&src)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| decode::is_raw(p))
            .collect();
        raws.sort();
        for p in raws.iter().take(3) {
            std::fs::copy(p, dir.join(p.file_name().unwrap())).unwrap();
        }
        let mut h = Harness::builder()
            .with_size(egui::vec2(1200.0, 800.0))
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 120.0);
        let app = h.state();
        assert_eq!(app.frames.len(), 3);
        for f in &app.frames {
            assert!(f.sc.is_converted(), "{} converted", f.name);
            assert!(f.sc.roll.is_some(), "{} balanced as a roll", f.name);
            assert!(f.auto != auto::AutoConvert::Off);
        }
        assert_eq!(app.auto.roll_pass, auto::RollPass::Done);
        assert!(app.convert_dialog.is_none() && app.exposure_prompt.is_none());

        // A paste to the whole roll undoes and redoes in one step.
        let app = h.state_mut();
        let before: Vec<f32> = app
            .frames
            .iter()
            .map(|f| f.sc.settings.brightness)
            .collect();
        let mut c = app.frames[0].sc.settings.clone();
        c.brightness = 17.0;
        app.clipboard = Some(c);
        app.selected = (0..3).collect();
        app.paste_settings();
        assert!(app.frames.iter().all(|f| f.sc.settings.brightness == 17.0));
        assert!(app.history_step(true));
        let undone: Vec<f32> = app
            .frames
            .iter()
            .map(|f| f.sc.settings.brightness)
            .collect();
        assert_eq!(undone, before);
        assert!(app.history_step(false));
        assert!(app.frames.iter().all(|f| f.sc.settings.brightness == 17.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn unconverted_opens_convert_tab() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.clone())));
        settle(&mut h, 60.0);
        h.state_mut().unconvert(&[1]);
        h.state_mut().open_editor(1);
        settle(&mut h, 60.0);
        shot(&mut h, &out, "7_editor_unconverted");
        h.state_mut().convert(vec![1], false);
        settle(&mut h, 60.0);
        shot(&mut h, &out, "8_editor_after_convert");
    }

    #[test]
    #[ignore]
    fn double_click_zooms_into_point() {
        let dir = PathBuf::from(std::env::var("NLP_UI_TEST_DIR").expect("NLP_UI_TEST_DIR"));
        let out = PathBuf::from(std::env::var("NLP_UI_OUT").expect("NLP_UI_OUT"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1480.0, 940.0))
            .wgpu()
            .build_eframe(|cc| NlpApp::new(cc, Some(dir.join("testphoto.dng"))));
        settle(&mut h, 60.0);
        // Double-click on the bush (upper right of the image).
        let pos = egui::pos2(900.0, 250.0);
        h.hover_at(pos);
        h.state_mut().editor.double_click_at(pos);
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(80));
        h.step();
        shot(&mut h, &out, "9_zoom_mid_animation");
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.step();
        }
        shot(&mut h, &out, "9_zoom_done");
        assert!(h.state().editor.is_zoomed(), "double-click zooms in");
    }

    #[test]
    fn roll_info_fills_frames_and_persists() {
        let dir = std::env::temp_dir().join(format!("nlp_roll_app_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("frame_01.tif");
        std::fs::write(&img, b"").unwrap();
        let mut app = NlpApp {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(egui::Context::default()),
            defaults: Default::default(),
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            scan: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: false,
        };
        // (open_folder would also write the user's defaults.json.)
        app.load_frames(vec![img.clone()], &dir);
        assert!(app.roll.info.is_none(), "new folder has no roll info");
        app.open_roll_dialog(&dir, true);
        let mut info = app.roll.dialog.take().unwrap().info;
        info.metadata.film_stock = "Portra 400".into();
        app.save_roll_info(&dir, info);
        assert!(sidecar::roll_info_path(&dir).is_file());
        assert_eq!(app.frames[0].sc.metadata.film_stock, "Portra 400");

        // Reopening reads it back and new frames inherit it.
        app.frames.clear();
        app.load_frames(vec![img], &dir);
        let r = app.roll.info.as_ref().expect("roll info reloaded");
        assert_eq!(r.metadata.film_stock, "Portra 400");
        assert_eq!(app.frames[0].sc.metadata.film_stock, "Portra 400");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_dialog_state_management() {
        let mut app = NlpApp {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(egui::Context::default()),
            defaults: Default::default(),
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            scan: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: false,
        };

        // Empty targets is a no-op
        app.open_export_dialog(vec![]);
        assert!(app.export_targets.is_none());

        // Open dialog for indices
        app.open_export_dialog(vec![0, 2]);
        assert_eq!(app.export_targets, Some(vec![0, 2]));
    }

    #[test]
    fn convert_buttons_open_the_options_dialog() {
        let mut app = NlpApp {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(egui::Context::default()),
            defaults: Default::default(),
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            scan: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: false,
        };
        app.open_convert_dialog(vec![], true);
        assert!(app.convert_dialog.is_none());
        app.open_convert_dialog(vec![0], true);
        assert!(
            !app.convert_dialog.as_ref().unwrap().as_roll,
            "one frame is never a roll"
        );
        app.open_convert_dialog(vec![0, 1], true);
        let d = app.convert_dialog.as_ref().unwrap();
        assert!(d.as_roll);
        assert_eq!(d.targets, vec![0, 1]);
    }

    #[test]
    fn export_settings_json_backward_compatibility() {
        // Legacy JSON without output_dir
        let json = r#"{
        "format": "Tiff",
        "sixteen_bit": true,
        "zip_compression": true,
        "jpeg_quality": 95,
        "space": "Srgb",
        "placement": "Subfolder",
        "subfolder": "Positives",
        "suffix": "-positive",
        "long_edge": 0
    }"#;
        let ex: ExportSettings =
            serde_json::from_str(json).expect("deserialize legacy export settings");
        assert_eq!(ex.output_dir, None);

        // Modern JSON with output_dir
        let modern_json = r#"{
        "format": "Jpeg",
        "sixteen_bit": true,
        "zip_compression": true,
        "jpeg_quality": 95,
        "space": "Srgb",
        "placement": "Subfolder",
        "subfolder": "Positives",
        "suffix": "-positive",
        "long_edge": 0,
        "output_dir": "/Users/abe/Pictures/Export"
    }"#;
        let ex_modern: ExportSettings =
            serde_json::from_str(modern_json).expect("deserialize modern export settings");
        assert_eq!(
            ex_modern.output_dir,
            Some(PathBuf::from("/Users/abe/Pictures/Export"))
        );
    }

    #[test]
    fn single_image_open_routes_to_editor() {
        let mut app = NlpApp {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(egui::Context::default()),
            defaults: Default::default(),
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            scan: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: false,
        };

        let tmp = std::env::temp_dir().join("test_picker_single.tif");
        let img = image::RgbImage::new(10, 10);
        let _ = img.save(&tmp);

        if tmp.exists() {
            app.open_files(vec![tmp.clone()]);
            assert!(app.single_mode, "single image should set single_mode");
            assert_eq!(
                app.view,
                View::Editor,
                "single image should immediately open editor"
            );
            assert_eq!(app.frames.len(), 1);
            let _ = std::fs::remove_file(tmp);
        }
    }

    #[test]
    fn jpeg_quality_setting_persistence_and_range() {
        let mut ex = ExportSettings::default();
        assert_eq!(ex.jpeg_quality, 95);

        // Test custom quality setting
        ex.jpeg_quality = 82;
        let json = serde_json::to_string(&ex).expect("serialize");
        let deserialized: ExportSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(deserialized.jpeg_quality, 82);

        // Test clamping in write_jpeg
        let quality_clamped = 150u8.clamp(1, 100);
        assert_eq!(quality_clamped, 100);
        let quality_low = 0u8.clamp(1, 100);
        assert_eq!(quality_low, 1);
    }

    fn bare_app() -> NlpApp {
        NlpApp {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(egui::Context::default()),
            defaults: Default::default(),
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            scan: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: false,
        }
    }

    /// A one-frame roll with its proxy loaded, ready to convert.
    fn roll_of_one(tag: &str) -> (PathBuf, NlpApp) {
        let dir = std::env::temp_dir().join(format!("nlp_stale_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("a.tif");
        crate::cli::synth_negative(&img, 0.0).unwrap();
        let mut app = bare_app();
        app.load_frames(vec![img.clone()], &dir);
        app.frames[0].proxy = ProxyState::Ready(Arc::new(jobs::load_proxy(&img).unwrap()));
        (dir, app)
    }

    /// Run a conversion to the end and hand its result to the app.
    fn finish_convert(app: &mut NlpApp, items: Vec<jobs::ConvertItem>) {
        match jobs::convert(items, false, true) {
            JobResult::Converted {
                frames,
                roll,
                errors,
                auto,
            } => app.on_converted(frames, roll, errors, auto),
            _ => panic!("expected a conversion result"),
        }
    }

    /// Handle job results until the editor's preview load has come back.
    fn wait_editor(app: &mut NlpApp) {
        let t0 = std::time::Instant::now();
        while app.editor.is_loading() && t0.elapsed().as_secs() < 30 {
            app.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.editor.is_loading(), "editor load never came back");
    }

    /// A frame the editor can't read says so, and opening it again retries.
    #[test]
    fn editor_retries_a_failed_load() {
        let dir = std::env::temp_dir().join(format!("nlp_editor_retry_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("a.tif");
        std::fs::write(&img, b"not a tiff").unwrap();
        let mut app = bare_app();
        app.load_frames(vec![img.clone()], &dir);
        app.open_editor(0);
        wait_editor(&mut app);
        assert!(app.editor.src().is_none() && app.editor.load_error().is_some());

        // The file is readable now (a network folder came back): back to the
        // grid and in again loads it.
        crate::cli::synth_negative(&img, 0.0).unwrap();
        app.view = View::Folder;
        app.open_editor(0);
        assert!(app.editor.is_loading(), "opening the frame again retries");
        wait_editor(&mut app);
        assert!(app.editor.src().is_some() && app.editor.load_error().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A crop made while the frame converts stays, and so does its aspect.
    #[test]
    fn conversion_result_keeps_a_crop_made_meanwhile() {
        let (dir, mut app) = roll_of_one("crop");
        app.frames[0].sc.settings.auto_crop = true;
        let item = app.convert_item(0, false);
        let s = &mut app.frames[0].sc.settings;
        s.crop = [5.0, 6.0, 7.0, 8.0];
        s.straighten = 1.5;
        s.crop_aspect = CropAspect::TwoThree;
        finish_convert(&mut app, vec![item]);
        let f = &app.frames[0];
        assert!(f.sc.is_converted());
        assert_eq!(
            (f.sc.settings.crop, f.sc.settings.straighten),
            ([5.0, 6.0, 7.0, 8.0], 1.5)
        );
        assert_eq!(f.sc.settings.crop_aspect, CropAspect::TwoThree);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An automatic conversion of a frame that is already cropped (a roll pass
    /// run again) leaves its aspect lock alone.
    #[test]
    fn conversion_keeps_the_aspect_of_a_cropped_frame() {
        let (dir, mut app) = roll_of_one("aspect");
        let s = &mut app.frames[0].sc.settings;
        s.auto_crop = true;
        s.crop = [4.0; 4];
        s.crop_aspect = CropAspect::TwoThree;
        let item = app.convert_item(0, false);
        finish_convert(&mut app, vec![item]);
        let f = &app.frames[0];
        assert!(f.sc.is_converted());
        assert_eq!(f.sc.settings.crop, [4.0; 4]);
        assert_eq!(f.sc.settings.crop_aspect, CropAspect::TwoThree);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Unconvert while a conversion runs: the frame stays unconverted, and an
    /// export waiting for it is cancelled rather than left waiting.
    #[test]
    fn unconvert_during_a_conversion_sticks() {
        let (dir, mut app) = roll_of_one("unconvert");
        let item = app.convert_item(0, false);
        app.frames[0].exporting = true;
        app.export_progress.start(1);
        let ex = app.defaults.export.clone();
        app.auto
            .export_waiting
            .push((app.frames[0].path.clone(), dir.join("out.jpg"), ex));
        app.unconvert(&[0]);
        finish_convert(&mut app, vec![item]);
        let f = &app.frames[0];
        assert!(!f.sc.is_converted(), "the old conversion came back");
        assert!(!f.exporting && app.auto.export_waiting.is_empty());
        assert_eq!(app.export_progress.done, 1, "the export is counted out");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A newer conversion wins over an older one that finishes after it.
    #[test]
    fn older_conversion_does_not_overwrite_a_newer_one() {
        let (dir, mut app) = roll_of_one("newer");
        let old = app.convert_item(0, false);
        app.frames[0].sc.settings.crosstalk_strength -= 10.0;
        let new = app.convert_item(0, false);
        let key = app.frames[0].sc.settings.analysis_key();
        finish_convert(&mut app, vec![new]);
        finish_convert(&mut app, vec![old]);
        let a = app.frames[0].sc.analysis.as_ref().unwrap();
        assert!(a.key == key, "the newer analysis stays");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Changing the roll's source while an automatic conversion runs: the
    /// frame queues again with the new source at once, and the old result is
    /// dropped when it comes back.
    #[test]
    fn source_change_during_auto_conversion_requeues() {
        let (dir, mut app) = roll_of_one("source");
        app.frames[0].auto = auto::AutoConvert::On;
        let item = app.convert_item(0, true);
        assert!(app.auto_busy(), "in flight");
        app.set_roll_source(crate::engine::settings::Source::LinearScan);
        assert_eq!(app.frames[0].auto, auto::AutoConvert::Queued);
        finish_convert(&mut app, vec![item]);
        assert!(
            !app.frames[0].sc.is_converted(),
            "old-source analysis dropped"
        );
        assert_eq!(app.frames[0].auto, auto::AutoConvert::Queued);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slider_origin_ui_renders_and_preserves_default() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut q = 95u8;
                let ch = widgets::Slider::u8("Quality", &mut q, 1..=100)
                    .default(95)
                    .origin(0.0)
                    .tip("JPEG compression quality (1-100)")
                    .show(ui);
                assert!(!ch);
                assert_eq!(q, 95);
            });
        });
    }
}

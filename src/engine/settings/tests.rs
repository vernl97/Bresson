use super::*;

#[test]
fn paste_keeps_conversion_inputs() {
    let mut dst = Settings {
        source: Source::VueScanRaw,
        color_model: ColorModel::Noritsu,
        crop: [1.0, 2.0, 3.0, 4.0],
        ..Settings::default()
    };
    let before = dst.analysis_key();
    let src = Settings {
        brightness: 12.0,
        color_model: ColorModel::Frontier,
        ..Settings::default()
    };
    dst.copy_edit_from(&src);
    assert_eq!(dst.brightness, 12.0);
    assert_eq!(dst.analysis_key(), before);
    assert_eq!(dst.crop, [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn export_presets_keep_the_destination() {
    let mut ex = ExportSettings {
        output_dir: Some("/out".into()),
        ..Default::default()
    };
    let l = &ExportPreset::builtin()[1];
    assert!(!l.matches(&ex));
    l.apply_to(&mut ex);
    assert!(l.matches(&ex));
    assert_eq!(ex.long_edge, 6000);
    assert_eq!(ex.output_dir, Some("/out".into()));
    ex.jpeg_quality = 80;
    let mine = ExportPreset::new(" Web ", &ex);
    assert_eq!(mine.name, "Web");
    assert_eq!(mine.export.output_dir, None);
    assert!(mine.matches(&ex) && !l.matches(&ex));
}

#[test]
fn crop_and_geometry_do_not_change_analysis_key() {
    let mut s = Settings::default();
    let initial_key = s.analysis_key();

    s.crop = [5.0, 10.0, 5.0, 10.0];
    assert_eq!(
        s.analysis_key(),
        initial_key,
        "crop must not alter analysis_key"
    );

    s.straighten = 2.5;
    assert_eq!(
        s.analysis_key(),
        initial_key,
        "straighten must not alter analysis_key"
    );

    s.rotation = 1;
    assert_eq!(
        s.analysis_key(),
        initial_key,
        "rotation must not alter analysis_key"
    );

    s.flip_h = true;
    assert_eq!(
        s.analysis_key(),
        initial_key,
        "flip_h must not alter analysis_key"
    );

    // Convert settings MUST alter analysis_key
    s.color_model = ColorModel::Frontier;
    assert_ne!(
        s.analysis_key(),
        initial_key,
        "color_model must alter analysis_key"
    );
}

/// The retired point sliders print the same through Whites and Blacks.
#[test]
fn point_sliders_fold_into_whites_and_blacks() {
    let line =
        |x: f64, whites: f64, blacks: f64| x * (1.0 + whites * 0.006) + blacks * 0.004 * (1.0 - x);
    for (wc, bc, whites, blacks, glow, fade) in [
        (50.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        (-50.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        (0.0, 50.0, 0.0, 0.0, 0.0, 0.0),
        (0.0, -50.0, 0.0, 0.0, 0.0, 0.0),
        (20.0, -30.0, 15.0, -10.0, 25.0, -40.0),
    ] {
        let mut v = serde_json::json!({
            "white_clip": wc, "black_clip": bc, "whites": whites,
            "blacks": blacks, "glow": glow, "fade": fade,
        });
        fold_point_sliders(&mut v);
        assert!(v.get("white_clip").is_none() && v.get("black_clip").is_none());
        let s: Settings = serde_json::from_value(v).unwrap();
        for i in 0..=10 {
            let x = i as f64 / 10.0;
            let (b, w) = (bc * 0.006, wc * 0.006);
            let clipped = (x - b) / (1.0 - b - w);
            let old = line(clipped, whites - glow, blacks + fade);
            let new = line(x, s.whites as f64 - glow, s.blacks as f64 + fade);
            assert!((old - new).abs() < 1e-4, "{wc} {bc} at {x}: {old} {new}");
        }
    }
}

/// Settings without the retired sliders are left alone.
#[test]
fn folding_leaves_current_settings_alone() {
    let mut v = serde_json::json!({ "whites": 12.5, "blacks": -7.0 });
    let before = v.clone();
    fold_point_sliders(&mut v);
    assert_eq!(v, before);
}

#[test]
fn unknown_choices_load_as_default() {
    let s: Settings = serde_json::from_str(r#"{"tone_profile": "Rich", "contrast": 7}"#).unwrap();
    assert_eq!(s.tone_profile, ToneProfile::default());
    assert_eq!(s.contrast, 7.0);
}

#[test]
fn analysis_key_deserializes_with_legacy_crop_fields() {
    let json = r#"{
        "source": "DigitalCamera",
        "image_type": "Negative",
        "color_model": "Basic",
        "pre_saturation": 3,
        "border_buffer": 500,
        "film_base": "Auto",
        "film_base_sample": [0, 0, 0],
        "rotation": 0,
        "flip_h": false,
        "straighten": 0,
        "crop": [0, 0, 0, 0]
    }"#;
    let key: Result<AnalysisKey, _> = serde_json::from_str(json);
    assert!(
        key.is_ok(),
        "legacy sidecar with crop fields must deserialize cleanly"
    );
}
